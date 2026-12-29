# Reserving the computer for a measurement

Chats run side by side on a computer, and that stays the default: builds, tests, game runs and
editors of several chats run together. A performance measurement is the exception. A benchmark,
a profiling run or a timing test is worthless when another chat starts an Unreal build or a game
in the middle of it, which used to make chats throw their results away (requested 2026-11-24).
So a chat that measures reserves the computer first, and the reservation is a real place in line.
First in line it waits a few minutes for a lull, the first moment no other chat runs heavy work,
while other chats work on; when none comes in that time, no other chat begins heavy work from
then on, so the wait never depends on the computer getting quiet by itself, which never happens
while several chats work (tuned 2026-11-25 from the history of every chat: holding everyone at
once would have held other chats' commands for at least 14.4 hours, and 61% of the measurement
windows ran beside another chat's build, test or game run).

The same broker hands out **build slots**, so that chats' builds take turns when memory runs short,
and **named reservations**, things one chat at a time holds across its calls, such as a
repository's landing turn (requested 2026-11-24, artifacts/time-backfill/agent-time-follow-up.md
§8). It runs **merge trains**, which land the branches several chats queued together, with one
merge, one pipeline and one push (requested 2026-11-27, below). A measurement of GPU work alone
reserves only that (`scope: "gpu"`), and other chats' builds and headless tests run on beside it.

What a chat waits for costs it as little as it can, in time and in attention (requested
2026-12-24, after a day on which one chat held others for more than 20 minutes: "I'm slightly
concerned may "unfocus" the model on what they're doing"). A month of refusals (25 November to 24
December) showed where the time went, and 2.0 was changed for it: a call that has not begun counts
as no work, a command that only reads never waits, a build or a test run waits at the gate without
a word for up to two minutes, only what usually takes more than five minutes waits before a
measurement's window opens, builds are sized by what they usually take, and each sub-agent has a place
in line of its own. Two days of 2.0.1 (24 to 26 December) showed two more: a wait ends with whichever
comes first of what an agent waits for ([What ends a wait](#what-ends-a-wait)), and no number says how
many builds run ([Which builds start](#which-builds-start-beside-others)). Each is told where it belongs
below.

The native broker is `src-tauri/core/src/reservations.rs`, with `reservations/tools.rs` (the agents'
tools and the gate), `reservations/light.rs` (light commands), `reservations/machine.rs`
(measuring the computer), `reservations/jobs.rs` (which chat a process belongs to),
`reservations/programs.rs` (programs chats left running, and stopping them, with
`wsl-programs.sh` and `wsl-stop.sh` inside WSL), `reservations/hold.rs` (processes that wait
for a window to end), `reservations/behind.rs` (what chats run in the background while another
measures), `reservations/soon.rs` (what they still start until its window opens),
`reservations/awaits.rs` (what an agent waits for in `pc_wait`), `reservations/builds.rs` (what a
command builds or runs), `reservations/fit.rs` (which builds start beside others),
`reservations/named.rs` (named
reservations and landing turns) and `reservations/train.rs` (merge trains). Every Windows chat and the WSL distributions this computer manages share
one broker, since they share the computer.

## How a measurement goes

1. **Prepare.** Reserve late: the agent builds, cooks, stages and finishes its own background
   work first, and calls
   `pc_status`, which lists what other chats run, the programs chats left running, the busiest
   and largest programs and whose they are: a chat's, Agent Studio's, the system's, or the user's
   own. Programs the user started are the only thing an agent asks the user about, with
   `studio_ask_user` (close them, or measure anyway), and it asks before reserving, so no other
   chat waits on the answer. What chats left running it handles itself (below).
2. **Reserve** once for the whole series of measured runs (five on/off pairs are one
   reservation, so the wait for other chats' work is paid once): `pc_reserve` with a purpose and,
   optionally, the minutes the measurement takes. The answer lists what still runs. A reply that
   reserves again within ten minutes of releasing hears that one reservation covers a series.
   First in line, the reservation waits for a lull (below); once its wait runs out, other chats
   start only what usually ends soon ([Until the window opens](#until-the-window-opens)), and once
   its window opens all their new commands and MCP tool calls wait, except light ones. With
   `scope: "gpu"`, for a measurement that reads only the GPU's own clock (what a pass costs, a GPU
   capture), only what renders waits or keeps the window closed (`builds::renders`, requested
   2026-11-27, after a measurement of frame times held every other chat's builds and test runs): a
   game, an editor or
   an engine's run not given `-NullRHI` (bluevox's `Run-Tests` runs its editor under it), browser
   tests (Playwright, `npm run verify`), and MCP tool calls of servers here, which may drive an
   editor. Other chats' builds take their slots as usual, processes their programs start are not
   held, and the report records the scope. **Frame times need the whole computer**: the processor
   prepares what the GPU draws, so a build beside a game delays its frames (the user, 2026-12-24:
   "in a game CPU and GPU work together"). Until then `pc_reserve` named frame times as what this
   scope is for, and a round of them measured beside other chats' builds had 30 to 60 slow frames
   where quiet rounds had 0 to 15.
3. **Wait for the window.** `pc_wait` returns once no other chat runs busy work, a command, an
   MCP tool call or background work that a reply of its own still runs and waits on, unless it
   sits idle (below), nor holds what it was asked to hand over.
   Background work and programs a chat left running after its reply ended (a dev server, an
   editor) do not keep the window closed; they are listed, with the programs other chats left
   running, so that the agent can stop them first, and they show in the report.
   While the reservation holds other chats' new work and its window stays closed, `pc_wait` also
   returns every ten minutes, counted from the call or from when the holding began, whichever came
   later (`HOLD_REPORT`, requested 2026-12-05, after
   two windows that never opened held three and four chats for 41 and 71 minutes while their
   agent waited in `pc_wait`): how long the reservation has held the others, how many of their
   commands it refused and how many chats wait now, and what the window still waits for, so the
   agent waits again or releases and measures later. Nothing ends by it. A window that waits for
   nothing that ends by itself is told of much sooner, to the chat whose work that is and then to
   the one that measures ([below](#work-that-never-ends-by-itself)).
4. **Measure** at once: warm up, run the whole series.
5. **Release early:** `pc_release` right after the last measured run, before reading logs or
   writing up. The answer is the report, whose Measurement line says whether the measurement ran
   beside other heavy work (below). A reservation also ends by itself when the reply that made it
   ends.

### Waiting for a lull

The first reservation in line does not hold anyone at first. Its window opens at the first moment
no other chat runs busy work, a command, an MCP tool call or background work a running reply of its
own waits on, other than idle work (below), and other chats work on until then: their commands go
through the gate, and a `pc_wait` of
theirs returns at once. Only when no such moment comes within the wait set in Settings →
Reservations (`Settings::lull_minutes`, three minutes unless changed, kept on this computer in app
data `reservations/settings.json`, never synced) does it hold their new heavy work, from then on
(below). A window that opens holds all their new work but light commands from then on, a hand-over
that closes it again included. Zero holds at once, as before
2026-11-25. The Reservations window shows the phase as Waiting for a lull, Waiting to start (Holding
until 2026-11-28) or Measuring, the gauge says it on hover, and the report says whether the window
opened at a lull or how long it waited for one
before holding the others (`lullMs` in the history).

### Until the window opens

Once its wait for a lull ran out, a reservation waits for the work begun before that, which may be a
test run of half an hour. What ends before that **older work** does keeps no window closed. So while
any of it runs, other chats go on with whatever **usually ends soon**, within five minutes, and only
the rest waits. Once the older work has ended every new command waits, and the window opens as the
last of what was let in ends (`reservations/soon.rs`, `Load`, `Reservation::waits_for_older_work`).
A refusal, `pc_status` and `pc_reserve`'s answer say which of the two holds now.

What ends soon (`Broker::load`):

- **A build or a test run of a kind that usually does.** How long each kind takes is kept as its calls
  end (`Broker::keep_time`; `reservations/times.json` in app data), its last ten times. What it
  usually takes at most is the second longest of them, or the longest of fewer than five. Work that
  failed counts only where it took longer than that, since a compiler's error, or its user's Stop,
  which Claude Code reports as a failure too, says nothing of how long it takes. A kind is what of
  the command builds or runs (`builds::paces`: `cargo test`, `build -check`, `run-tests -filter`), in
  its repository, or in its folder where this computer reads none, as inside WSL. Several in one
  command go by what each takes until they were timed together five times: the last of them may not
  have run.
- **A build nobody timed yet** whose agent waits for it. An engine's tests, and what `cargo run`
  starts, wait until they were timed five times: where fewer times said that such tests end soon, 2 runs
  of 18 took longer, and 10 of 698 where more did.
- **Any other command its agent waits for**, browser tests among them, whatever time it gave it, but a
  server (`builds::lasts`). Codex's hook does not say whether its agent waits, and its commands count
  as waited for.

What is left in the background waits, unless its kind is known to end soon. So do games and editors,
whose program may stay as their command returns, Monitors, MCP tool calls and a workflow's commands. A
chat that handed over starts nothing more.

The older work is what running replies ran as the reservation began to hold the others, never what a
chat had left running, which wakes as that chat replies again. It counts only while it works by itself,
or no window would open. Whether work is idle is told of a chat, not of its commands: a
chat's idle server would wake with each build the chat was let in, and let in the next one. So only the
readings made while its chat ran nothing newer tell (`Alone`). Over about the last minute they must
have found no pause of ten seconds, beside which a window opens, or found the work busy for half of the
time at least. A long job that waits for something counts on once it works again. A watcher soon counts
no more, nor does what no reading could tell of for five minutes, since its chat ran something newer all
that time. A window that opened once lets nothing in, though it closes again for a chat asked to hand
over.

An agent refused in such a pause hears from its `pc_wait` once what it wanted may start after all
(`Reservation::turned_away`).

Four more things keep a window from opening beside what still runs:

- What the gate lets start counts from its answer on (`soon::count`). Codex reports a command a moment
  later. Until then it counts while its chat works, for five minutes at most, and takes a build slot by
  its compilers alone.
- What a sub-agent runs goes on counting with the reply of the message that took over its own
  (`Broker::routed`), and ends with the sub-agent where that was stopped in it. What it sends to the
  background after that is followed by nobody.
- A build or a test run counts though its chat is idle, for five minutes from its start
  (`Call::may_go_on`): it may wait for a lock that other work holds, and compile as that ends.
- The builds of the chat that measures go before the others' in line, as the window waits for theirs.

The rule was judged on what agents ran from 25 November to 25 December 2026. 95% of the 13,900 builds
and 74% of the 3,100 runs ended within five minutes. Knowing what each kind had taken before it, the
rule lets 75% of them in, of which 2.5% took longer than that and 0.5% twice as long. Of 89,000
commands that neither build nor run and whose agent waited for them 1% took longer than five minutes;
of 4,000 left in the background 44% did, and what the same script took before did not tell which.

Then the 101 measurements of the whole computer that had held a Claude chat before their window were
replayed, each of the 476 agents they held going on with the commands it really ran afterwards, at
their real length. Until 2026-12-24 every command but the light ones waited all that time: the agents
waited 129 hours, 148 times for twenty minutes or more. Letting run what neither builds, tests nor
draws, with no raised timeout, leaves 105 hours and 115 such waits, because an agent held on a short
command wants a build or a test within half a minute in the median. This rule leaves 80 hours and 74
waits (requested 2026-12-25, hours after nineteen chats had waited 35 minutes for another's test run
of 30: 18 hours that morning, 8 with the first of the two, 5 with both). The windows open 1.5 minutes
later on average and 12 at most, and that is counted in. The replay knows no pauses: it takes the older
work to have worked until it ended. The rule pays off until that takes 1.7 times as long for what runs
beside it, and before any time is known it leaves 84 hours. Three or eight
minutes instead of five spare less, as does letting builds in only once the hold lasted some minutes,
or again while one that was let in ran over.

### Idle work

Work that only waits never keeps a window closed (requested 2026-11-25, after four chats waited on
a computer at 3.6% CPU behind a pull request watcher that slept between its polls and could run
for three hours, while the measurement waited for it to end). While the first reservation's window
waits, and while it is open, the broker reads the computer every two seconds, and each chat's work
is what its CLI's job ran between two readings (`machine::work`): the job's own CPU time
(`JobObjectBasicAccountingInformation`, which counts processes that already ended, so a command's
short processes count however briefly each runs), less the CLI's own process and the programs it
left running ([below](#coordinating-with-other-chats)). A chat whose CLI runs in a WSL distribution is read there too,
one reading at a time (`programs::wsl_work` with `wsl-programs.sh`), since this computer sees all
of WSL as one virtual machine: its CLI's tree there, with the time of the children each process
waited for (the `c` lines) and of processes that began between the script's two samples. Work in
progress that has kept less than a quarter of a core busy (`machine::IDLE_CORE`) by every reading
of the last ten seconds (`IDLE_FOR`) is idle, so a watcher between its polls, a server waiting for
requests or a command waiting on the network does not keep the window closed. A call is judged by the
readings since it began (`State::began`): until 2026-12-24 a chat that had been thinking counted as
idle in the second its test run began, and a window could open beside it. A build or a test run is not
idle in its first five minutes, whatever the readings say ([above](#until-the-window-opens)). A reading older
than fifteen seconds (`STALE`), or one that could not read the chat, tells nothing, and the window
waits for that work again (inside WSL, WSL's virtual machine then judges it, below). `pc_status` marks idle work, the holder's answers list it apart, and
the window that opens says it goes on beside it. Idle work that a reading then finds busy counts
as work that ran beside the measurement; work that stayed idle shows in the report on a line of its
own (`idle` in the history, Other chats' idle work in the Reservations window) and never marks the
measurement. While the window is open, a WSL chat whose idle work it opened beside is read inside
WSL every ten seconds (`WSL_DURING`, `wanted_inside`), so that such work is named when it wakes,
as a chat's on this computer is; a reading costs a launch of the script and a second of sampling
there, so an open window reads only those chats, and one that opened beside no idle WSL work
reads nothing inside WSL.

Inside WSL, a reading that gets no answer tells nothing, and WSL's virtual machine judges the
work instead (requested 2026-12-05, after a WSL distribution that stopped answering kept two
windows closed for 41 and 71 minutes while three and four chats were held: a workflow's command
there never ended, and every reading of it inside WSL ran out its 60 seconds and counted as busy).
This computer reads the machine every two seconds with everything else, as one process
(`vmmemWSL`, `vmmem` before it; `machine::wsl_cores`), and no work inside WSL keeps more of a core
busy than all of it: while no fresh reading inside WSL tells of a chat, its work there is idle once
the machine has kept under a quarter of a core for ten seconds (`wsl_idle`), and a fresh reading
inside WSL, when one answers, outweighs it. Windows lets no program that is not elevated open the
machine's process (`OpenProcess` fails with ERROR_ACCESS_DENIED), so its times come from the list
of every process's that Task Manager reads (`NtQuerySystemInformation`, `every_process` in
`machine.rs`); until then readings and reports had it at no CPU and no memory. `pc_status` and the
holder's reports name a distribution whose readings get no answer, and for how long; restarting
WSL (`wsl --shutdown`) ends everything it runs, other chats' work included, so agents ask the
user first.

### Work that never ends by itself

A page server goes on until somebody stops it, so one that works while nobody uses it kept a window
closed for as long as it ran (requested 2026-12-25: "the chat "Unexpected Images Appearing Before
Chat Ends" stuck all other chats due to a background work"). On the evening of 2026-12-24 two
measurements waited 22 and 18 minutes, with nine and eleven chats held, the last eleven minutes of
each for the servers that chat's agent had started for browser tests and forgotten. Four things came
together:

- The servers worked for nobody. Node on Windows reads a watched folder that was deleted without
  end, and `npm run build` deletes `build`: about one core, from then until the server ends.
  `vite.config.js` leaves that folder unwatched since (`src/lib/page-server.test.ts`).
- Their agent waited in `pc_wait` for the measurement that waited for its servers, and nothing told it.
- The chat that measured heard after ten minutes, and asked it to hand over.
- It did, in two seconds, both times. Its servers ran on and still counted, since the reply handing
  over had begun them itself, while both agents heard that nothing was left running. Claude Code's
  two-hour limit on background commands ended the first, and the user's Stop the second.

So `builds::lasts` tells from the last thing a command runs whether it goes on until it is stopped (a
package's `dev`, `start`, `serve`, `preview` or `watch` script, Vite, `node serve.mjs`, `--watch`),
ends by itself (a build, tests, a script called `check` or `verify`), or does not say. While
everything that keeps the window closed is work left in the background that goes on
(`Reservation::note_stuck`), its chat hears so once that lasted twenty seconds in all (`STUCK`,
`Broker::tell_stuck`): at once where it waits, else with its next call, and how to end it, with its own
tools or with `pc_release` and `background: true`. Work whose command does not say counts where its
chat waits in `pc_wait` for that measurement, or in line behind it to measure. The chat that measures
hears a minute later (`UNANSWERED`), when its window still waits for that work, and whether the other
has read what it was told, so that it asks for a hand-over, waits on or releases. What counts for
nothing: work the last reading found idle, which lets the window open a moment later, and other
chats' short commands, which come and go meanwhile. Each chat hears of the same work once. What it
has not read is taken back once that work keeps the window closed no more, and said again where it
does again (`forget_stale`). The history keeps who was told, when, and when it read it (`told`).

Nobody hears of work that ends by itself, however long it takes, since a message costs its reader's
attention. In the month before, 93 windows had waited twenty seconds or more for nothing but
background work: 47 for builds, tests and pipelines (269 minutes), ten for a server (79 minutes), and
36 for work whose command does not say (214 minutes). Of the 10,660 commands agents had left in the
background until then, `lasts` reads 387 as going on, all but one of them servers, and 4,489 as
ending; it knows 117 of the 124 that their agents called a server.

Reservations take turns, first come first served: the first holds the computer, the others wait
in line, and their own chats' commands wait for the first like everyone else's. A chat that
reserves again only updates its purpose and estimate. Nothing is capped: a reservation, a wait
and a queue last as long as their chats need; a reservation ends only when its chat releases it
or its reply ends. While it holds the others with its window closed, the holder's `pc_wait` says
how it stands every ten minutes, so its agent chooses; that ends nothing.

## What waits, and how

- **Claude chats.** Each chat process registers a `PreToolUse` hook callback for `Bash`,
  `PowerShell`, `Monitor` and every MCP server's tools in its `initialize` request, beside the
  compaction hooks: `tools::GATED`, `^(Bash|PowerShell|Monitor|mcp__.+)$`, anchored because
  Claude Code (2.1.332) tests a matcher that is more than names as a regular expression anywhere
  in the tool's name, where `Bash` alone would match `BashOutput`. The running reply
  answers it: with no opinion when the computer is free, the call is light, or the chat holds the
  reservation itself (its sub-agents included); otherwise with a refusal that names the chat
  measuring and its purpose and tells the agent to call `pc_wait` and run the command, or make the
  call, again. A refusal rather than a held answer, since a measurement may last for hours, in which
  its agent may have other work to do, and Claude Code (2.1.332) refuses a call
  whose hook does not answer within its timeout, 180 seconds here ("PreToolUse hook did not respond
  before its timeout"). A build or a run that only waits for a slot or for room is held instead, for
  up to two minutes ([Held at the gate](#held-at-the-gate)). A turn a parked process starts by itself
  between replies, for a
  background task's report or another session's message, has no reply to answer it: the
  process's output reader answers its hook callbacks, the gate's and the others', with no opinion
  (`pool::Lent`, which lends it the CLI's input until the next reply claims the process), so its
  commands run as they would without the gate, and the hold below lets what they start run too,
  as what that chat's CLI started itself. From 1.4.0 until this was found (2026-11-25), every
  command of such a turn was refused at the timeout. What else such a turn asks is refused as a
  reply would refuse it (`providers::parked`), so the turn never waits for an answer that cannot
  come: Agent Studio's own tools answer with an error saying no reply runs, permission prompts are
  denied (a removal the safety check stopped as a reply refuses it), and an MCP server's form is
  cancelled; only the list of its tools and their start, which belong to the reply that launched
  the process, are left. Claude Code names an SDK callback
  `PreToolUse:Callback`, which Work history leaves out, as it does the others of these tools
  (`PostToolUse`, `PostToolUseFailure` and `SubagentStop`). It also reports a call as started before
  it asks the gate, so a call the gate refused counts for nothing: it never keeps a window closed
  nor shows in a report as work that ran. Neither does a call that has not begun because an earlier
  one of its message runs (`ToolActivity::waiting`, `Broker::tool`). Until 2026-12-24 one counted as
  running: an agent that wrote `pc_wait` and its build in one message had that build take a slot
  while the `pc_wait` before it waited for that slot, and a few such chats together held every slot
  for good. On 2026-12-22 four agents did, from 15:39 to 17:46 and again until 18:59, with 13 chats
  stuck behind them.
- **Light commands** run anyway (`light.rs`): reading files, listing folders, searching text and
  asking Git about the checkout, every part of the command line. Since 2026-12-24 so do what agents
  read with most besides: `sed`, `cut`, `awk`, `diff`, `od` and `jq`, `sleep`, what a shell does
  itself (`export`, `exit`), a light command behind `time`, `timeout 60` or `xargs` or in
  `find … -exec`, comments, `2>&1`, a `$(…)` that only reads, arithmetic, and a POSIX shell's
  `for`, `while` and `if` over them. One such part had made the whole command wait, so that of the
  1,245 commands measurements held in a month 398 only read. All 196,247 commands of that month
  were put through the rule: 97,607 are light where 41,502 were, none of the builds and runs among
  them. A backtick, a substitution that does more,
  `Invoke-Expression`, `& $variable` or any program the list does not name makes the command wait.
  So does a script block, unless it is the block a `ForEach-Object`, `Where-Object` or
  `Sort-Object` runs for each item (`%`, `?`, `foreach`, `where`), or a `foreach (...)` loop's over a
  variable, quoted names or a light command, and every statement in it is light (requested
  2026-11-27, after a loop that only read files waited out a measurement); a statement reading a
  variable's property (`$_.FullName`, `$_.Length -gt 100`), a PowerShell variable set to a light
  command (`$text = Get-Content log.txt -Raw`) and read-only .NET calls (`[IO.File]::ReadAllText`,
  `[IO.Path]::`, `[regex]::`) are light too. So is an `if (...) { ... }`, with its `elseif`s and
  `else`, whose condition reads a variable (`$?`, `$LASTEXITCODE -eq 0`, `-not` or `!` before it)
  or is a light command (`Test-Path out.txt`), and every statement of whose blocks is light
  (requested 2026-11-28: Windows PowerShell has no `&&`, so its agents chain with
  `git status; if ($?) { git log -1 }`); a condition that calls, groups or assigns waits.
- **Git's landing steps** -- `add`, `commit`, `fetch`, `merge`, `pull` and `push` -- are light for
  a chat that holds its repository's landing turn (`light::is_landing_light`, `landing_in`;
  requested 2026-11-28, after a bluevox landing waited 16.6 minutes behind a measurement for a
  commit and a push of seconds, and the main branch moved meanwhile, which cost it its whole
  pipeline again under the turn). A held turn holds up every chat waiting to land, and those steps
  end in moments; they change a checkout and may run its hooks, so they are never light for other
  chats, whose refusal of one says so, and a running one of the holder's is light too, so it does not
  count as work beside the measurement unless its processes use a core (`machine::Window::beside`).
- **MCP tool calls** wait like commands (requested 2026-11-25, since a chat driving an open
  editor through unreal-mcp loads the computer as much as a command does). Both agents name an MCP
  tool `mcp__<server>__<tool>` to their hooks (`activity::mcp_tool`), and the broker decides by
  the server (`Broker::gate_call`): Agent Studio's own tools, `pc_wait` among them, answer for
  themselves, and servers whose tools run elsewhere, claude.ai's connectors (`claude_ai_…` in
  Claude Code), the one through which a chat keeps its pages on claude.ai (`claude-artifacts`) and
  Codex's apps (`codex_apps`), go ahead like light commands
  (`light::remote_server`); every other server may drive a program here and waits. A call
  already running keeps the window closed until it ends, as a command does: the tool decoder
  records which server and tool a call reaches (`ToolActivity::connected`, never shown), and
  `pc_status` and the report name it `<tool> of <server>`. `call_mcp_tool`, which reaches the
  servers of another place of this computer, waits in its own handler, for both agents.
- **Codex chats** on Windows get the same refusal (`reservations/codex_gate.rs`, found
  2026-11-24 on Codex 0.172). Codex runs `preToolUse` hooks before a shell command (its tool is
  `Bash` to hooks, as in Claude Code) and before an MCP tool call, and blocks either when a hook
  answers `permissionDecision: deny` with a reason; the hook's matcher is a regular expression
  on the tool's name, `^(Bash|mcp__.+)$`. Each Codex chat's app-server starts with such a hook given as a session flag,
  `-c hooks.PreToolUse=[...]`, which Codex adds to the user's own hooks: this app's program in
  its gate mode (`--pc-gate`), run as PowerShell runs a quoted path (`& '…' --pc-gate`; Codex
  runs hook commands through PowerShell, and a hook that fails lets its command run). The gate
  reads the hook's input, asks the running app over a named pipe whether the chat may run the
  command (the pipe's name and the chat's id reach it in the app-server's environment), and
  prints Codex's refusal when it may not. Codex runs a session-flag hook only once it is
  trusted by a hash of its definition, which it does not document: once per Codex executable
  and gate command, an app-server started with the hook and no thread lists its hooks
  (`hooks/list`), and the key and hash it reports go with every launch after
  (`-c hooks.state={<key> = {trusted_hash = …}}`, merged with the user's own trust entries),
  kept in memory and in app data `reservations/codex-gate.json` under the whole session flag, so
  a change of the hook's definition, its matcher included, asks Codex again: Codex skips a hook
  whose definition changed. A build or a run that only waits for a slot or for room is held here too,
  for up to 20 seconds ([Held at the gate](#held-at-the-gate)). Work history shows the gate
  only when it blocks a command. `thread/start`'s `config` does not register hooks, and the
  `untrusted` approval mode, whose requests the app could have held, is gone from Codex 0.172.
- **WSL Codex chats** run the same gate. Their hook command is this app's program at the path
  the distribution reaches it by (`'/mnt/c/…/agent-studio.exe' --pc-gate`, run by the
  distribution's shell), which WSL's interop starts on Windows, and `WSLENV` carries the pipe's
  name and the chat's id into the distribution and back out to the program. Their trust is read
  as on Windows, from an app-server started in the distribution, and kept in memory for the run.
  A distribution whose interop is turned off cannot start the program, and Codex then runs the
  command.
- **What runs** is what the replies running on this computer report: each command and monitor
  from its start until it ends (`Broker::tool`, fed by every chat run's events), and the
  background work chats' CLIs keep (`background_work`). A command is named, and judged light, as
  its agent wrote it: lines a CLI hook put before it, running a script under a `hooks` folder,
  are left out, as the window's `primaryCommand` leaves them out (a user's Codex `PreToolUse`
  hook may prepend one to every command, which made every Codex command read as that line).
- **Processes that begin while a window is open** in another chat's job wait, frozen at birth,
  until the reservation ends (`hold.rs`). A program a chat left running, such as an editor
  compiling shaders or a server rebuilding after a change, or background work its reply left,
  starts work that no gate sees. Each chat's job tells the app of every process that begins in
  it (a completion port, `JOB_OBJECT_MSG_NEW_PROCESS`), and the app suspends it at once, as
  Task Manager's Suspend does, before it can do much. It lets it go when it is plumbing
  (consoles, WSL, error reporting, this app's own gate) or light (Git, ripgrep), when its chat
  measures or was asked to hand over, and when its chat's CLI started it: anything a replying
  chat's CLI runs now, whose commands the gate looks after, and, in a chat that no longer replies,
  what its CLI started itself since the window opened, such as an MCP server it connects again.
  What a program or background work begun before then starts waits. Only processes born while
  a window is open wait, so work in progress always finishes, and they run again when the
  reservation ends, before a program of theirs is stopped, and when the app quits. Those
  waiting are kept in app data `reservations/frozen.json`, so a start after a crash resumes
  them. Windows only: WSL's processes are not Windows processes.

`pc_wait` waits as long as the computer stays reserved. Its answer, like every answer of these
tools, goes back to the CLI through the run's own channel (`Session::rx`), so a long wait never
holds up the reply's loop, and Stop ends it.

A Codex chat waits for the computer as a Claude chat does (requested 2026-12-16: "In practice I
want parity between the two"). A Claude chat's `pc_wait` holds its turn until it returns. Codex's
code mode, which every model of Codex 0.178 uses (`tool_mode: code_mode_only`), runs a tool from a
script cell that yields to the model after 30 seconds, or after one when the model asks, and the
model could then go on working, end the cell or end its turn instead of waiting. So each Codex
chat's app-server starts with `features.code_mode.direct_only_tool_namespaces=["agent_studio_waits"]`
(`codex_gate::direct_waits_flag`), which offers the tools of that namespace among the model's own
rather than inside the cell, and a new thread has `pc_wait` there (`codex_chat::WAITS_NAMESPACE`),
and since 2026-12-20 `chat_wait` beside it, reading what Claude reads of them. Its model calls it directly, and its turn waits for the answer
with no request to the model meanwhile: an installed Codex held a wait for 70 seconds so
(`installed_codex_waits_for_the_computer_as_a_claude_chat_does`), where the same call in a cell
yielded after 30. A Codex that does not know the option refuses to start with it, so each Codex is
asked once in a run (`features list` with the flag, `codex_gate::direct_waits`) and goes without
it when it refuses, which the process remembers (`Process::direct_waits`). The flag replaces a list
the user's own configuration gives. A direct wait ends only when Codex gives it up (below), since
what the agent's cells still run is work it left running, as a Claude chat's background commands
are. A thread keeps the tools it started with, so a chat begun before, or on a Codex without the
option, calls `pc_wait` from a cell as before.

Where a Codex chat calls `pc_wait` from a cell, its wait also ends once its agent no longer waits
in it (requested 2026-12-16, after a Codex chat read Waiting for the computer for eight minutes
while it worked; `CodexWait` in `reservations/tools.rs`). That chat called `pc_wait` in a cell that
yielded after a second, went on searching files and writing its answer, and ended the cell, which
Agent Studio never heard of. So a wait Codex gives up ends without an answer: its request resolved
(`serverRequest/resolved`, as when its turn ends) or its call's item ended before its answer went
back. A wait its agent goes on working beside ends with where the chat stands (`wait_status`),
told that `pc_wait` waits only while it does nothing else: going on is a call, or an answer to the
user, after a step of the agent's own since the wait began. A step is its thinking, a note or a
request of its that ended; a call before one was asked for beside the wait, in the same request.
Either way the chat counts as waiting no more: its card and its row's hourglass go, and so does its
place among the chats waiting and in the report's time waited. Codex's `pc_wait` says so in such a
thread, so that its agents call it once nothing is left to do but what waits. One whose own
reservation holds the others meanwhile hears that too, with the choice to wait for its window or to
release, and one that still waits for something hears not to end its turn instead
(`went_on_status`). A message the agent sends the user meanwhile says nothing of it, since the same
request may have asked for both. An agent in Persistent mode can also rest beside the wait, which
then goes on: its answer ends the rest (`ANSWERED_WHILE_RESTING`), where the agent would otherwise
sleep on, for hours if need be.

An agent may work on rather than wait, as long as it keeps no other chat waiting (the user,
2026-12-16, for Codex chats beside Claude ones). So what comes for a chat reaches it whether or not
it waits in `pc_wait`: its reservation's window opening, its turn at a name or landing coming, a
build slot or room kept for it (`grant_news`). Until then only `pc_wait` told it, and a chat that
worked on could hold the computer, a landing turn or a kept slot without knowing it while the
others waited for nothing. A chat whose `pc_wait` runs hears it from that wait (`Listening`);
another hears it as a message, with its next tool call, or at once while its reply only waits or its
agent rests.
Nothing is said twice: what a wait, a reservation's answer or a turn's answer already told, no
message tells again, and a wait hears at once what came before it began.

### What ends a wait

A wait ends with **whichever comes first** of what its agent waits for (`reservations/awaits.rs`,
requested 2026-12-26): the build or run the gate turned back has its slot or room, the command or MCP
tool call a measurement refused may run, its turn at a name comes, its branch on a merge train landed or
came back, or the window of its own reservation opens. The rest keeps its place in line, and the answer
names it, as in "A build slot is free for you after 3m 2s: run your build now. The slot waits 2m for it.
Your turn at bluevox-next pipeline has not come yet: call pc_wait again to wait for it." What comes at
the same time is told together.

Until then a chat's turn came before all else its agents waited for. Of the waits of two days, 40 that a
turn ended had been for something else as well: the chats of one project hand its pipeline on as a named
reservation, whose holder kept it for 42 minutes in the median, and meanwhile a build whose slot had
come, or a command a measurement no longer held, went on waiting, 17 hours longer in all than it had to.
Seven were sub-agents', which had asked for no turn: told that their chat held it now, one released it,
and with it its chat's place in a line of over an hour.

- **An agent waits for what it asked for or was refused itself**: its own reservation, turns and
  branches (`Reservation::agent`, `Turn::agent`, `Car::agent`) and the work the gate turned back
  from it. A sub-agent never waits for its chat's turn or window. One told to land or to measure for its
  chat asks for that with `pc_reserve`, which keeps the chat's place and makes that agent the one that
  waits, as its `pc_wait` says when it has nothing of its own to wait for. A chat's own agent with nothing
  of its own waits for what its sub-agents asked for, since one may have ended and left it that. What a
  wait began to wait for it goes on waiting for, though another agent of the chat asks for the same
  meanwhile (`Seen`), and both hear that it came.
- **What was turned back is remembered**, each kind of work once (`State::turned_away`), until the like of
  it goes ahead (of the same weight, and as heavy at least), a wait says that it may, or the reply ends. So
  an agent that calls `pc_wait` a while after its refusal hears at once that its command may run, though the
  measurement ended meanwhile or its slot went to the next, rather than waiting for a turn that takes an
  hour more. A build turned back stays what it waits for while a command that builds nothing runs, or a
  build that soon ends. A chat that hands over waits for that measurement's end too, as it is told to.
- **A window that is open comes first**: an agent hears of the turns and branches it still waits for once
  it measured and released. A reservation that ends under a wait ends it as an error, which names the rest.
  Until its window opens, an agent whose earlier refusal is over hears that what measures nothing may run.
- **A slot it heard of** ends no second wait for something else: an agent that wants that build no more was
  told of it by every wait for the two minutes the slot is kept.
- **A measurement of GPU work alone** ends the waits for what it lets run, builds and headless tests, and of
  agents that were refused nothing. Of what was turned back it is remembered whether it draws on the GPU.
- **Its time report** counts the wait by what stopped its work: held by a measurement, waiting for a slot
  or room, then waiting for its window, and for its turn when that is all it waits for. A measurement
  that holds the computer beside such a wait held nothing of it, and its report leaves it out.
- **A turn that comes while another chat measures** is told at once, since Git's landing steps run even
  then, with the hint that the rest of its work waits.
- **`pc_release` that names nothing gives back what is held**: the chat's reservation, else the names it
  holds, and for a sub-agent only what it asked for itself, or its chat's open window. A place in line
  goes by its name alone (`landing: true` or `name`). Of the four places given up since they are counted,
  the three that were meant had been named, and the fourth was the sub-agent's above. With nothing to
  give back the answer names what the chat keeps (`Broker::nothing_released`). A reservation of the
  computer that waits behind another chat's has no name, so a release gives it up only where the chat holds
  nothing else (`Broker::release_unnamed`): a chat that held its landing turn and waited in line to
  measure lost that place with the release that was to end its turn.
- **What became of a branch** on a merge train is a message (`Message::branch`) for the agent that queued
  it, or its chat's own once that one or the reply ended. A sub-agent that waits reads what other chats
  write to its chat, whose own agent it may hold up, and none of what Agent Studio tells that agent. It
  reads that once and leaves it there (`Message::read_by`): the chat's own agent may be at work, and an ask
  to hand over that only a sub-agent read kept the others waiting.
- **What an agent leaves unheard** for a minute (`UNHEARD`), a turn, a window or what became of a branch,
  its chat's own agent hears as another's, also while it waits: a Codex sub-agent ends without a word. One
  that was only busy hears it all the same.

## Build slots and memory grants

Several heavy builds at once compete for memory before they compete for the cores: with three or
four chats building, free commit fell to 3.5 GB on 2026-11-24 and a shell could not start a
thread. A cap inside one project's build script sees none of the others, so the broker counts every
build on the computer and holds a chat's build at its gate while another would not fit
(`reservations/builds.rs`). Reading the free memory once, as a build asked to start, was not enough
(2026-11-26): a build that started with 6.1 GB of commit free lost a compiler to an internal error
when other chats' builds and games, started after it, took the rest, and one build hung for 94
minutes on a full page file while its chat held a landing turn. So what starts is **granted** its
memory, which the broker holds for it until it ends.

- **What a command asks** is read from it (`builds::weight`): a **build** (Unreal's `Build.bat`,
  `RunUAT` and UnrealBuildTool, a project's own build script, a `.ps1`, `.bat`, `.cmd` or `.sh`
  script whose name starts with "build", `cargo build`, `test`, `check` and `clippy`, `dotnet build`
  and `test`, `cmake --build`, MSBuild, Ninja, make and Tauri's release build, through a shell such
  as `pwsh -File` or `bash -lc` too); a **build of a few files** (a build script run with `-Check` or
  `-SingleFile`, which compiles the files a change touched and links nothing); or a **run**, a game,
  an editor or a test run of an engine (`UnrealEditor` itself, or a project's `Run-Game`, `Run-Net`,
  `Run-Tests` or `Run-Editor` script). A build script's dry run (`-WhatIf`) asks nothing, and of
  several commands on one line the heaviest counts. It is found **wherever it stands**
  (`light::statements`): in a loop, a condition, a script block, parentheses or a substitution, behind
  `timeout`, `time` or `xargs`, after `$out =`, or as the script a variable names. Until 2026-12-24 one
  that stood there asked for nothing: 2,738 of the month's 12,494 builds and runs started without a
  slot or a grant. A text a command writes, a heredoc or a here-string, asks nothing unless a shell
  runs it: handed to one, or written to a script the command names again. The same gate as reservations asks, Claude's
  `PreToolUse` callback and Codex's `--pc-gate` hook.
- **What builds now** is every chat call that builds while it runs (`Call::weight`, a build of a
  few files apart, which takes no slot) and, from the compilers and linkers on the computer (`cl`,
  `clang`, `rustc`, `link` and the like), every other build, one for each driver they run under
  (UnrealBuildTool, `dotnet`, `cargo`, MSBuild…): a chat's build left in the background, a Claude app
  or terminal session's, or one the user started by hand.
- **Available memory** is the free commit less what the work started before usually still takes: for
  each grant what its work usually uses (`Grant::usual`: a measured build what its kind holds on
  average, any other work what it was granted) less what its chat's processes use now beyond what they
  used as its work began, such as the chat's CLI (`available`). So a build that has not grown yet, or a
  game run between its loads, still keeps its room. The grants of one chat's agents count together, since
  nothing tells which of them took what.
- **A build always starts alone.** Which builds start beside others goes by what their kind takes
  ([below](#which-builds-start-beside-others)). A build of a few files needs 4 GB available
  (`LIGHT_FREE`), unless no grant holds memory; it takes no slot, nor waits for the last build to grow,
  nor behind the builds in line, and neither does a run.
- **A run needs what runs of its kind took** (requested 2026-11-27, after a 30-second filtered
  test run waited 4 and 16 minutes for the 8 GB every run asked): its kind is its program or script
  and the flags that change what it takes (`builds::signature`: `run-tests -filter`,
  `run-game -mode net`, `unrealeditor-cmd -nullrhi`), and it needs the most the last ten runs of
  that kind took, a quarter more and half a gigabyte, between 2 and 16 GB (`builds::run_need`), or
  8 GB (`RUN_FREE`) before one was measured. A run's peak is the most its chat's processes used
  beyond what they used as it began, read with every look at the computer while its grant holds,
  and kept with its kind when the grant ends, once it held ten seconds (`keep_peak`), in
  `reservations/peaks.json` beside the history.
- **A build waits a while for two compilers** (requested 2026-11-27, after two bluevox builds ran 12
  and 15 minutes on one compiler, granted 3.5 GB while 15.7 GB of commit was free and held for other
  chats' runs, where the same builds took about four minutes on six to eight): one that would be
  granted less than two compilers (`builds::FEW`) while other chats' work holds memory that may
  free waits up to three minutes since it first asked (`FEW_WAIT`), then starts with what there is;
  alone, it starts at once.
- **A grant** (`builds::grant`): a build gets what is available less 3 GB left to the rest of the
  computer (`GRANT_KEEP`), between one compiler and eight (`GRANT_MOST`), and a build of a measured
  kind what its kind usually holds; a build of a few files up to two compilers; a run what it needs. The broker writes it to the chat's file in app data,
  `reservations/grants/<chat>.json` (`{"bytes": …, "weight": "build" | "light" | "run",
  "grantedAt": …}`), which every Windows chat CLI's commands find by the `AGENT_STUDIO_PC_GRANT`
  variable (`chat_env`, beside `AGENT_STUDIO_PC_CHAT`, the chat's id), so that a build script runs as
  many compilers as its grant holds: bluevox's `Tools/Build.ps1` runs one for each 3.5 GB of it.
  A grant ends once its call ended (or never started within two minutes) and the chat's compilers
  stopped, since a build left in the background goes on after its call; one whose compilers were
  never seen has 30 seconds to start them (`settle_grants`). Until 2026-12-24 each held its memory for
  those 30 seconds, though half of the builds take less. What an agent's last work held is free for
  its next at once, but for a build it left in the background, which holds its memory on into the
  chat's next replies while it compiles, and no longer while the program it built runs on, as
  `cargo run` left open for its user may for hours. The file goes with the last grant of its chat,
  tells of the newest until then, and the app's start clears them all. The
  window shows the grants held (`grants` in `pc_state`). Claude Code reports a command as started
  before it asks the gate, so the gate ties the grant to that call (`name_grant`); Codex may report
  it after, and the call takes its grant then. Until 2026-12-16 only the latter happened, so a Claude
  chat's grant ended two minutes after it began, as one never started: up to a minute and a half
  after a short build, and while a longer game or test run still ran. A call that goes with the
  reply that reported it, as one does when a message takes over a reply that waits for background
  work, holds its grant while its chat's CLI still lists it.
- **Waiting** is first come first served among builds; a run or a build of a few files behind a
  build that waits starts when there is room for it. When work
  ends, or the computer's two-second look finds room, a slot, or room for a run, is kept for the
  first that fits for two minutes, with the memory it will be granted set aside: a command held at
  the gate (below) starts, and an agent that was refused has its `pc_wait` return, so that it runs its
  command again. While a measurement holds the computer, only the
  measuring chat gets a slot (any chat, beside one of GPU work alone), whatever waits in line before
  it, and until its window opens a build that usually ends soon, while older work keeps that closed:
  a place it holds is in nobody's way until it ends, and a slot kept for one is given
  back (`Reservation::holds_place`; found 2026-12-24: two days before, a measuring chat had waited behind four
  builds its own window held, with 19 chats waiting for it, until it gave its measurement up). A place
  in line ends with its chat's reply.

The wait shows in the reply's Time report as **Waiting for a build slot** (`slot`, On hold), apart
from the build's own time, which before counted the wait inside a build script as compiling. The
history keeps every wait for a slot or for room as it ends (requested 2026-11-27, since a chat's
waits for room left no trace once its reply ended): `"kind": "wait"`, with the chat, what it asked
(`weight`, its `label`, the `signature` of a run or of a build of a kind, and `needBytes` for a run
and a build of a measured kind), why it waited at the last look
(`why`: `line`, `memory`, `processor`, `ramp`, `compilers`, `room`, or `slots` where memory cannot be
read), when it asked, when a
slot was kept for it and when it ended, how long it waited (`waitedMs`), and how (`endedBy`:
`started`, `unused` when the slot kept for it went to the next, `stopped` when its command was given
up while the gate held it, `agent` when the sub-agent it was of ended, `reply` or `closed`).

### Which builds start beside others

No number says how many builds run at once (`reservations/fit.rs`, requested 2026-12-26: "can't this be
fully dynamic (it decides when it can fit more based on previous runs, always adaptive)?"). A build
starts beside others once what builds of its kind usually take is free beside what the work under way may
still take. Until then as many ran as the computer has eight cores, four here, each keeping a quarter more
than its kind's highest peaks free until its command ended. In two days 629 builds waited 31 hours for
that, 25 of them behind a build that waited itself, on a computer with 40 GB of commit free in the median.
On the day before, half of the builds had started without asking (their commands were read wrong until
2.0.2), and the computer ran out of memory in some fifteen spells, which ended builds, films and tests.

**What a kind takes.** A build's kind is the compiler drivers it runs with their subcommand
(`builds::build_signature`: `cargo build`, `cargo test --release`, `dotnet build`, `cmake --build`,
`tauri build`) in the repository it runs in (`build_kind`): its `origin` remote, else its common Git
folder, as a landing turn names it, so that every checkout and worktree of a repository shares its kinds,
or the folder outside one, where the CLI reports the command runs (the hook's `cwd`, a sub-agent's
worktree included, else the chat's folder). The broker keeps of the last ten builds of each kind what it
took at its most (`peaks.json`), held on average while it ran (`means.json`) and how many of the
processor's threads it wanted (`threads.json`), beside the history. They are read with every look at the
computer while the build's grant holds, beyond what its chat's processes used as it began, and count once it
ran ten seconds, its chat's compilers were seen (one that compiled nothing, or one inside WSL, would teach
its kind to ask too little) and nothing else of its chat held memory beside it (`keep_peak`). An agent told
that a slot is free for one build may run another on it: that one is sized and taught by its own kind.

Builds do not peak together. Over two and a half hours of this computer's readings (2026-12-26), four at
once held 63% of the sum of their peaks at most in the median, and 86% in 98 of 100. So averages are what
adds up, and the way from there to a peak partly evens out (`Usual`):

- `bytes`, what one holds on average: the mean of those ten, or 55% of its mean peak where only peaks are
  known;
- `spread`, how far one may go above that: to its mean peak, and as far as the peaks of its kind differ,
  the squares of both added. A kind measured once or twice is taken to differ as kinds usually do (60%);
- `threads`, those it wants: running or ready to run (`machine::wanted`), and six where none was
  measured. What a build gets instead shrinks as the processor fills, which would let ever more start: over
  21 minutes of a full processor 28 builds got 3.7 on average of the 5.5 they wanted, one of them 4 of 21.
  Linux tells no such threads here, and a build there teaches the processor time it got.

A build new in its repository goes by the same commands in others once five of their builds were measured,
else by its program's builds (`Broker::usual`), so that a first `cargo doc` in a new clone is a `cargo`
build and no Unreal one.

**When it starts** (`Room::short_of`). Beside others a build needs

- the commit free, less what the work under way still takes to its averages, to hold its own average and
  twice the common spread (`CARE`; the root of all spreads squared and added, its own among them), with half
  a gigabyte left;
- some RAM left once the other builds hold their averages. Short of RAM the computer slows down rather than
  fail, and idle programs give theirs up, so that it asks no more than that. What a build script, a game or a
  test run is granted is what it may take in all, sized by the commit there is, and leaves RAM only as it
  takes it: counted whole, one script with 40 GB of commit and 18 of RAM free let no other build start until
  it ended;
- no more threads than three times as many as the computer has, counting what the builds under way usually
  want and its own.

What it waits for its agent and the window say (`Room::why`): `memory` or `processor`, and `line` for the
builds behind it, brought up to date with every look. Where the computer's memory cannot be read, one build
runs for each eight cores as before (`slots`). A build the gate let start counts from then on, before its CLI
reports it, and a merge train once it compiles. One that did not ask, as the user's own do not, counts as
running, and what it holds as memory that is not free, but nothing is set aside for what it may still take.

**A kind never measured** anywhere, and a build whose script or tools go by its grant, as bluevox's
`Tools/Build.ps1` does, or by the memory free, as Unreal's own tools do, starts beside others with 10 GB
available (`builds::BESIDE_FREE`) and once the last such build had 30 seconds to take its memory
(`builds::RAMP`), and is granted what is left. That goes by bluevox's measurements: a compiler of its
module commits 2.5 to 3.5 GB (`builds::COMPILER`), one build alone ran 8 compilers with 17 GB free, and
two heavy builds together took free commit from 17 GB to 2.3.

**How it was judged.** Two days of the chats' builds, 4,028 of them, ran again on simulated computers under
2.0.2's rule and this one: each agent asked for its next build as long after the last as it had, builds
grew and shrank as recorded ones did and wanted half as many threads again as those had got, all that wanted
the processor shared it, other programs came and went with their memory, and an agent whose build ran out of
memory asked for it again. The waits are the average of 24 such computers, and the builds that ran out of
memory, whose number varies much from one to the next, the median.

| Commit left to builds, in the middle | Waits in 2.0.2 | Now | Out of memory in 2.0.2 | Now |
| --- | --- | --- | --- | --- |
| 50 GB | 34 h | 13 h | 6 | 3 |
| 45 GB, others wanting 28 of 32 threads | 91 h | 42 h | 18 | 15 |
| 35 GB, others wanting 28 of 32 threads | 195 h | 110 h | 97 | 74 |
| 25 GB | 392 h | 244 h | 349 | 333 |

Builds ran 4 to 13% longer beside each other, two or three at once on average and up to eleven.

What did not help was left out:

- **a margin that learns from shortages**, growing after each and shrinking while none comes: a third to a
  half fewer builds ran out of memory, which other programs mostly take, for up to nine times the waits;
- **a margin that goes by how much the other programs usually grow**, or a few gigabytes more kept for them:
  no less time lost in all;
- **peaks in place of averages**: half as much waiting again;
- **waiting for idle threads**: up to eight times the waits, as the processor is often full whatever builds
  do (this computer's was through two hours of readings);
- **a lower bound on the threads wanted**: were builds to want four times as many as recorded, one at half
  as many again as the computer has saved nothing, and at its own number builds waited longer than before.
  Without any they lose no more time here, where memory runs out first, but a computer of much memory and few
  cores would start all of them at once;
- **letting a later build pass** one that waits for memory, or **having a build wait though no other runs**:
  no difference.

### Held at the gate

A build, a game or a test run that only waits for a slot or for room is not refused at once: the gate
leaves its hook unanswered until there is room, for up to two minutes, and only then refuses it
(`tools::HOLD`, `Shell::held`, `Session::hold_call`, requested 2026-12-24). The agent hears nothing of
it: its command starts later. Before, each such wait gave it a refusal to read, a `pc_wait` to call
and its command to run again, for something it could do nothing about. Of the month's waits 57% had
ended within 30 seconds and 81% within two minutes, 27 seconds in the median. A longer one is told,
so that the agent works on something else meanwhile. A measurement's hold is always told, since
nobody knows how long it lasts: one that begins to hold the build ends the wait at once, for a build
that usually ends soon as the older work its window waits for has ended.

- **Claude Code** waits for a hook as long as its `timeout` says, 180 seconds here
  (`GATE_TIMEOUT_SECONDS`). With 2.1.358 a command whose hook was
  answered after 70 seconds, and one after 660, ran once, with nothing of it in what the model reads.
  The answer goes through the run's own channel, as `pc_wait`'s does, so the reply's loop goes on. A
  command given up, as when its turn is stopped, leaves the line (`control_cancel_request`,
  `Session::observe`), and one still held as its reply ends, as a sub-agent's in the background may
  be, is refused then and keeps its place (`let_go`). A call of these tools under way then, such as that
  sub-agent's `pc_wait`, ends with an answer that says so; until then it was never answered, and the
  sub-agent waited for good once a message took its chat's reply over.
- **Codex** waits 20 seconds (`codex_gate::HOLD`). Its models run commands from script cells that hand
  back after 30 seconds, after which an agent would ask after its command again and again, and Codex
  runs the command of a hook that ran out of its 30 seconds, some of which the gate's program takes to
  start on a busy computer. When Codex ends the hook, its pipe closes and the place goes to the next;
  a command that runs all the same counts as running. An installed Codex's build, held for 10 seconds,
  ran once, 1.2 seconds after its slot was free, and its agent read nothing of the wait
  (`installed_codex_starts_a_held_build_without_a_word_of_the_wait`). One held past the hook's time ran
  as Codex gave the hook up, and counted from 0.2 seconds later until it ended
  (`installed_codex_runs_a_build_whose_hook_ran_out_and_it_counts`).
- **In the window** a held command reads **Waiting to run**, as one Claude Code holds back behind an
  earlier call does, and the wait is no part of its own time (`gate_holds` in
  `protocol/activity/queue.rs`). The chat's hourglass, the card in its reply and its Time report
  (Waiting for a build slot) show it as they show a wait in `pc_wait`; a sub-agent's is that
  sub-agent's time, not its chat's.
- A workflow's command waits as it did, since no agent reads of it.

### A place for each agent

A chat's sub-agents build side by side, and each has a place in line, a slot kept for it and a grant
of its own, as the chat's own agent has (`Asker`, requested 2026-12-24). Until then a chat had one of
each: whichever agent asked first took the slot that came for another's build, which was refused
again, and a build that started took over the grant of the one still running. A sub-agent's build was
refused again after its slot had come 21% of the time (66 of 316), a chat's own 2% (15 of 634). An
agent's builds and its runs, which take no slot, wait in places of their own (`SlotWait::is_for`), so
that tests it goes on with meanwhile leave its build its place.
Claude Code names the sub-agent to its hooks (`agent_id`), by which the gate also knows whose
`pc_wait` a call is, as the call carries its hook's `tool_use_id`; a Codex sub-agent works in a thread
of its own. A sub-agent's `pc_wait` returns for what was refused to it, whatever turn its chat is in line
for ([What ends a wait](#what-ends-a-wait)). A window or a turn is told to the agent that asked for it,
whatever others of its chat wait for meanwhile, and to its chat's own once a sub-agent left it unheard
for a minute (`UNHEARD`), as one that is gone does. A place goes with its sub-agent, as Claude Code
says that it ended: by its `SubagentStop` hook, or for one that was stopped or failed, of which no hook
tells, by the notification of its task, whose id is the agent's (`Broker::agent_ended`, seen with
2.1.358). What it had reserved is then its chat's own agent's to hear of. A Codex sub-agent's place
goes with its chat's reply. The Reservations window lists every place under the chat it belongs to.

## Named reservations and landing turns

A reservation can hold a thing instead of the computer: `pc_reserve` with `name` (a shared folder,
an editor that holds a project's assets) or `landing: true`, the landing turn of the repository
the chat's folder belongs to (`reservations/named.rs`). One chat at a time holds a name, first come
first served; the others wait in `pc_wait`, and their wait is **Waiting for its turn** (`turn`,
On hold) in their Time report. Names read the same however they are written (case, spaces, folder
separators). A landing turn's name is the repository's `origin` remote (`github.com/owner/repo`,
whether written as https, ssh or `git@`), else its common Git folder, read from Git's own files,
so every checkout and worktree of a repository shares one turn, a WSL folder's included through its
`\\wsl.localhost` path. Agents run the full pipeline first, on their branch merged with a freshly
fetched main branch, and take the turn only then: under it they fetch again and push at once when
the main branch has not moved, or merge what came and run again the checks it could affect, then
push, and give the turn back right after the push (requested 2026-11-26, after five chats waited 77
to 172 minutes in line while each holder ran its whole pipeline under the turn). So another chat's
landing never makes theirs redo its whole pipeline (38 minutes redone one afternoon), and none
waits through another's. A named reservation holds nothing else: other chats' commands run. It
ends with `pc_release` and its `name` or `landing`; `pc_release` alone releases the names a chat holds
when it holds no reservation of the computer, and never a place in line. `pc_status` lists each name with
its holder and those waiting, and the history keeps each turn (`"kind": "turn"`, its `endedBy`
`release`, `reply`, `stalled` or `closed`).

A turn **outlives the reply that took it** by five minutes (`TURN_KEEP`, requested 2026-11-26: a
message the user sent ended a reply waiting on its build, and its chat lost the landing turn and its
place, going back to the end of the line): the chat's next reply takes it on as it starts
(`run_started`), held or still in line, and it ends only once that time passed with no reply of its
chat (`watch_turns`, `endedBy: "reply"`). A reply that takes its chat over from one that only waits
begins before that one ends, which hands it the turn (`run_ended`); until 2026-12-26 the turn ended five
minutes later, though the chat worked on. Closing the chat (Move to History, deleting it) ends it at
once (`chat_closed`, from `release_conversation` with `closed`).

A turn whose holder's work **stalls** goes to the next in line (requested 2026-11-26, after a build
hung 94 minutes on a full page file while its chat held the landing turn and four chats waited).
While a chat holds a turn, the computer is read every ten seconds (`STALL_READ`), and its work is
the chat job's CPU since the last reading (`machine::work`, as for idle work above). When the chat
runs a build or a run (`builds::weight`) or background work, is not waiting in `pc_wait`, and that
work keeps under a quarter of a core (`machine::IDLE_CORE`) for ten minutes (`STALL_WARN`), the
holder hears it may have stalled, once, with its next tool call; after twenty (`STALL_RELEASE`) the
turn goes to the next chat in line, when one waits, and the holder hears why (`endedBy:
"stalled"`). Work that uses the CPU again starts the count afresh, a chat thinking between calls
runs nothing to watch, and a chat inside WSL, whose work this computer's readings do not see, is
not watched. The Reservations window marks a held turn kept for its chat's next reply, or whose
work has used no CPU, and the chat's row in the sidebar says so on hover.

A Codex agent in Persistent mode can **rest** for hours with its reply running on, so nothing takes
what its chat holds from it. Once it has rested for a minute (`REST_HOLDS`) while other chats are in
line for a name it holds, or while the window of its own measurement is open, it is told so, once for
each thing it holds, which wakes it to release it, or to sleep on because its work still needs it
(`wake_holders`).

## Merge trains

Landing one chat at a time still redid work when several chats were ready together: every push
moved the main branch under the next chat in line, which merged it and ran its pipeline again under
the turn (2026-11-26: turns held 31, 26 and 11 minutes in a row). A repository with a **merge
train** lands the branches queued together instead (requested 2026-11-27, `reservations/train.rs`):

- **The repository says how**, in `.agent-studio/train.json` in its main checkout (the folder whose
  `.git` every worktree shares, `named::main_checkout`): `{"branch": "main", "command":
  ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "Tools/Land-Train.ps1"],
  "maxCars": 4}`. Without it `pc_land` says so, and the chat lands with its landing turn.
- **A chat queues its branch** with `pc_land` and a purpose (another branch of the same chat rides beside
  it; until 2026-12-26 it silently took the first one's place), once the branch, merged with a freshly
  fetched main branch, passed its own pipeline and is committed. The car carries the commit its
  checkout's branch is on, read from Git's own files (`named::head`); a checkout on the main branch
  itself or with a detached head is refused. The checkout is **the one the chat works in now**
  (`named::working_checkout`, requested 2026-11-28, after bluevox chats begun in the main checkout
  and working in a worktree of it through `EnterWorktree` were refused, their folder being on main):
  a Claude chat's CLI reports its working folder with each hook (`cwd`), which the session keeps from
  its own agent's hooks, not a sub-agent's (`Session::working`); when that is in the repository of the
  chat's folder, or the folder is in none, its branch lands, else the folder's. `path` names another
  checkout or worktree (relative to where the chat works), as a Codex chat, whose CLI reports none,
  needs to. Calling it again brings a waiting car up to date in its
  place, a landing turn the chat held or waited for at that repository goes, and `pc_release` with
  `landing: true` takes a car that has not left off the train (`Broker::withdraw`). A car needs no
  running reply; closing its chat takes it off.
- **A train leaves** once cars wait (`board`): it asks the repository's landing turn in line with
  the chats landing by hand (its id, `train:<repository>`, stands in for a chat's in turns, slots and
  grants), then, once the turn came and no measurement holds the whole computer, a build slot, and
  takes up to `maxCars` cars, earliest first (`depart`). Its memory grant is held until its build has
  compiled, however long it takes to start.
- **It runs the repository's command** in the main checkout, in a job of its own, so its builds count
  as a chat's and a measurement waits for it (`train::run`): `AGENT_STUDIO_TRAIN_CARS` names a JSON
  file of the cars (`{"train", "repository", "branch", "cars": [{"id", "chat", "title", "purpose",
  "worktree", "branch", "sha"}]}`), `AGENT_STUDIO_TRAIN_RESULT` the file it writes what became of
  each car to (`{"landed": [ids], "sha", "ejected": [{"id", "reason", "log"}], "requeue": [ids],
  "note"}`), `AGENT_STUDIO_TRAIN_DIR` a folder for its logs (app data `reservations/trains/…`, with
  `train.log`, what it printed), and `AGENT_STUDIO_PC_GRANT` its grant. It exits 0 once it wrote its
  result; it is stopped after three hours (`train::LONGEST`). bluevox's `Tools/Land-Train.ps1` merges
  the cars onto a fresh main branch in a pooled worktree, resolves the conflicts of its changelog's
  top entries, runs one build and the whole suite, finds the car that broke it by prefixes, pushes
  once and pulls the main checkout.
- **Each car's chat hears** what became of it with its next tool call, and its `pc_wait` returns
  then (`Waiting for its turn` in its Time report): landed (at which commit, on a train of how many,
  in how long), ejected with the reason and the log, or waiting for the next train, which it boards
  first. A train whose command failed gives its cars back to wait for the next; two failing in a row
  give them back to their chats to land by hand (`train::FAILURES`). The chats waiting for the
  landing turn by hand hear that the main branch moved, and `pc_status` lists the trains, their
  cars and what the last trains landed.
- **The history keeps each train** (`"kind": "train"`: its cars with their outcome and reason, the
  commit it pushed, its note, the error that stopped it), its turn (`endedBy: "train"`) and its wait
  for a slot.

## Leases: what a chat holds while it stays open

A chat's work may hold something of a project's for longer than a reply, such as bluevox's claim on
a built worktree of its pool, which its next tasks build in (requested 2026-11-26: "Agent Studio
knows when a chat is closed"). Every Windows chat CLI starts with a folder of its own in its
environment, `AGENT_STUDIO_LEASE` (app data `leases/<chat>`, `src-tauri/core/src/leases.rs`), where a
project's scripts write what the chat holds: bluevox's `Tools/Claim-Worktree.ps1` leaves a lease file
there beside its claim, and treats a claim whose lease file is gone as no claim. Agent Studio
removes the folder when the chat is closed, moved to History or deleted (`release_conversation` with
`closed`, which a Viewer sends through the relay as its `release` job's `closed`), and as the window
starts for every chat the workspace no longer holds (`prune_leases`), a chat deleted while the
computer was away. The app's start, which moves saved chats to History, closes none, and neither
does a History move that arrives by sync. Nothing else in Agent Studio reads a lease: what it means
is the project's.

## Coordinating with other chats

Agents coordinate by themselves, so the user is asked only about the user's own programs
(requested 2026-11-24).

- **Messages.** `chat_message` writes to another chat that is replying on this computer. It reads
  the message with its next tool call: in a Claude chat, a `PostToolUse` hook callback that every
  chat process registers beside the gate answers with the message as `additionalContext` (10
  seconds' timeout, answered with no opinion while the process is parked, as the gate is), and one of
  `PostToolUseFailure` with a call that fails, for which Claude Code runs no other (until 2026-12-29
  nothing came with those: an agent whose command was stopped or had failed read its messages only
  with a later call, or never); in a
  Codex chat, the gate before its
  next command does (`codex_gate`, `additionalContext` beside a command it lets run, which
  Codex 0.172 hands the model); and in either, the answer of any of these tools, a message
  ending a `pc_wait` early. A reply that only waits makes no call to read it with, so it reads it at
  once (`Mail` in `reservations/tools.rs`; found 2026-12-08, when a message lay unread for 8 minutes
  while its reader waited for a pipeline). A Claude reply whose turn ended while it waits for
  background work has an idle CLI: the reply's loop writes it the message, without a human's origin
  and with what to do next (`WHILE_WAITING`), the CLI begins a turn, and the reply waits on after it.
  The reply does not end before the CLI replayed the message, so one sent just as that work reports
  is read too. A wait for a workflow run's end (`workflow_status` with `wait: true`) answers with the
  message. A Codex agent that rests in Persistent mode, for hours if need be, is woken by it: the
  message goes to its turn with what to do next (`WHILE_RESTING`). What Agent Studio itself tells a
  chat goes the same way, such as that the work it runs
  under a turn may have stalled, which a chat waiting on that work used to hear only once it ended.
  Only the chat's own agent reads it with its calls, never a sub-agent, which hears only of the slot
  or room kept for a build of its own: Claude names a
  sub-agent's calls with `agent_id`, and a Codex sub-agent works in a thread of its own, which
  the gate compares with the chat's. The reply shows it in its Work history as a record of its
  own, Message from another chat, with the text in its details and when it came, and 2.0's window
  lists it among the chat's Messages with other chats too. A chat that is not replying
  cannot read one, so the sender is told at once, and a message its reader's reply ended before
  reading goes back to its sender as a notice. Only a chat the sender started with `chat_start`
  ([CAPABILITIES.md](CAPABILITIES.md#chats-agents-start)) takes one while idle, as its next message:
  the broker leaves that call to the window (`Broker::reads`, `Session::for_idle_chat` in
  `workflow_calls.rs`), which also takes the `account`, `model` and `reasoning` the chat goes on with. Codex refuses a steer without input, so only a rest
  is ended by one, with the message as its text, which says that it is not the user's. The window's snapshot lists the messages chats sent each other
  that their readers have not read yet (`messages`: an id, sender, reader, when it was sent and
  whether it asks to hand over), published as one is sent, read or goes back, so the sidebar
  draws each as a wire from its sender's row to its reader's and marks the reader's row with an
  envelope until it is read (requested 2026-12-06, `src/lib/sidebar-motion.ts`); the text stays
  with its reader.
- **What the window is told.** The broker works out each state for the window while nothing else
  changes it, and tells the window afterwards, sometimes once the history is on the disk. The window
  shows the last one it was told until something else changes, so an older state told last stayed: a
  chat waiting in `pc_wait` read a message the moment it was sent, the window heard that it was read
  and then that it was sent, and the envelope stayed (reported 2026-12-08: "one time the message icon
  stayed there forever, even after a long time"; 12 times in 4,000 with four other chats in line).
  Each state now takes a number as it comes to be (`revision`), the window is never told one after a
  newer one and keeps the newer of two itself, as when the state a page reads as it starts arrives
  late (`watchPcReservations`), and it is told before the chats that wait are woken
  (`Broker::publish`, `tell`).
- **Claude Code's own messages.** A Claude chat can also write to another Claude session with
  Claude Code's own SendMessage, which its ListAgents finds (requested 2026-12-07, after a chat
  asked to write to another did so and the user "didn't saw the animation playing, neither saw on
  the receiving chat that they received a message, only that they sent one back";
  `src-tauri/core/src/reservations/peers.rs`). Each Claude session takes such messages on a pipe of
  its own, which its `init` line names (`messaging_socket_path`), so what each chat's CLI
  prints tells which session is the chat's, which chat a SendMessage call wrote to (its `to`: a
  session's name, looked up in the CLI's `sessions` folder, of which Agent Studio reads the
  sessions' JSON files alone, or `uds:` and a pipe) and when its reader took it: the CLI
  replays a message it takes as a parent user line of its own (`origin.kind: "peer"`). Such a
  message joins the snapshot's `messages` as one `chat_message` sent does, so it travels to
  its reader's row and waits there in an envelope until read, and it stays 1.8 seconds after its
  reader took it (`READ_SHOWN`), since an idle reader takes it at once; one whose sending this
  computer did not see, as from a WSL chat, travels as it is read, from a sender here.
  Not every message is read, nor each under its own id (probed 2026-12-08 with Claude Code 2.1.339;
  until then each case below left its envelope in the sidebar for as long as the reader's CLI ran):
  - Several messages of one session that begin a turn are read together. The CLI replays each but the
    last on a line of its own, then all of them on the line that begins the turn, under the id of the
    first (`origin.members`). That line marks everything the session sent so far as read, and the
    chat shows the words of each, where it showed the first one's alone. Messages taken between
    two calls of a turn come one by one.
  - A message between sessions in different permission modes, as from a chat in Build to one in
    Plan, is held for an approval that only a terminal can ask for, and expires after five minutes.
    A session can refuse every message (`crossSessionInbound`), and one that repeats the message
    before it is dropped. Only the first of these shows in the reader's output
    (`peer_message_hold`), but half a second later the sender's CLI prints what became of each in an
    `informational` system line that names whom it wrote to, as the call did. That line takes the
    first message still unread there out of the window (`turned_away`); one that is let through
    after all travels once it is read. That happens once both sessions are in one mode, as a chat in
    Plan is with those in Build when its plan is approved (probed 2026-12-27 with Claude Code 2.1.358).
  - Whatever else becomes of one, a message read takes with it those the same session sent before,
    since a CLI takes them in order, and one still unread leaves once its reader has had no reply
    running for a minute (`UNREAD_KEPT`): an idle CLI takes a message at once.

  Its sender's reply records it as one of `chat_message` (requested 2026-12-27), with its words, the
  summary its agent wrote for whoever watches, and the chat it went to: that of the pipe its call
  named, or of the session its name means in the list the sender's CLI keeps. The reply goes on while
  that is found (`Session::find_addressee`), and until then, as where the session is no chat here, the
  record names the session, or another Claude session. Inside WSL the list is asked for by a script
  (`wsl-sessions.sh`), in a tenth of a second, since it holds hundreds of files of CLIs that are gone,
  whose names repeat: of several sessions by one name it is the one that is a chat here, and nobody
  says which where two are. What becomes of a message afterwards its record leaves out, as that of
  `chat_message` does: one its session holds, refuses or drops stays recorded as sent.

  A replying
  reader shows it in its Work history as Message from another chat; a reader whose reply had
  ended answers it in a turn of its parked CLI, which becomes a reply of that chat with the
  message above it ([NATIVE-SESSIONS.md](NATIVE-SESSIONS.md), Messages from other chats).
  `pc_status` names the other chats replying now, which `chat_message` reaches, and the
  caller's messages of either kind not read yet.
- **Handing over.** A chat may still need something the measurement waits for, such as an editor
  it works with. Rather than waiting for its whole reply, the chat holding the computer asks it
  with `chat_message` and `hand_over`: that chat's commands run again while it finishes, and the
  window waits for it (an open window closes again, its readings dropped). It hands over with
  `pc_release` (`Broker::hand_over`): its CLI stops the commands it runs in the background, whichever
  of its replies began them (`Broker::halt`: Claude Code's `stop_task`, Codex's
  `thread/backgroundTerminals/terminate`), Agent Studio closes the programs it left running, and its
  commands wait from then on, also while the reservation still waits for a lull and where its reply is
  stopped meanwhile. The answer names each with what became of it, and what the window still waits
  for, such as a sub-agent's command. A command that did not stop within ten seconds keeps the window
  closed no more, and whatever the chat starts afterwards does as ever (`Reservation::lets_go`). A
  Monitor goes on, since it rarely works and may be all that brings its agent back, and the window
  waits while it works, as for any other work; one over a server is that server, and is stopped. A measurement of GPU work alone stops only what renders. Codex says of no command that
  it runs in the background: one does once its agent took a step of its own after the request that
  began it (`Broker::codex_stepped`), but for a sub-agent's, which may look at its tests now and then,
  unless that is a server. Its reply
  ending ends the ask too, closing nothing, and a chat that read an ask hears when the
  measurement no longer needs it.
- **Stopping background work alone.** A chat told that a window waits for its background work alone
  has that stopped with `pc_release` and `background: true`, told or not, and nothing else
  (`Broker::stop_background`): an editor it left open stays, and so do its own place in line and its
  turns. Of its programs only those are closed that ran under its CLI until then, which what was
  stopped left behind. It answers no ask to hand over, which stands until the chat hands over what it
  holds. A bare `pc_release` always releases what the chat holds, unless it was asked to hand over.
- **Stopping.** `pc_stop` stops what a chat that is not replying left running, or the calling
  chat's own programs: the programs `pc_status` lists for it by number, and with `background`
  the background work its CLI keeps, by releasing that CLI as History does (its next reply starts
  it again). A replying chat is asked to hand over instead.

A **program** a chat left running is a process in its job that what started it let go of, by ending,
as the shell of a command that opened an editor or a server does, grouped with the processes it
started under the topmost of them. A console's host is none, since it goes with the programs in it.
Inside a WSL distribution a chat's processes are those that carry its launch's
job in their environment (`AGENT_STUDIO_JOB`, which every process its CLI starts inherits):
`wsl-programs.sh` lists them, with their CPU over a second and their memory, and the CLI from its
launch's marker. They are ended with TERM, then KILL after up to ten seconds (`wsl-stop.sh`), and a
launch ends what is left of them when its CLI ends. Elsewhere a process that outlives its parent
says nothing of whose it was. A program with a window is asked to close as its close button asks
(`WM_CLOSE` to its shown top-level windows, a window another shown window owns closing with it), so
it may still ask about unsaved work, and it is waited for while it works on closing: one that sits
idle for 15 seconds may be asking something, and one still busy after two minutes is left to
finish, both reported so that the agent asks the user. What it leaves running without a window then
ends. A program without a window is ended. Every process is checked by when it began before
anything is sent to it, so a process that took another's id is never touched.

## Workflows

A workflow's work takes part in reservations as a chat's does (requested 2026-12-03: "Are
workflows aware of the reservations? It should"; docs/WORKFLOWS.md).

- **Its chats.** Agent and Screen steps and a dynamic workflow's agents are chats, whose commands
  wait at the gate and which reserve, wait for slots, take landing turns and ride merge trains as
  any chat does. Between their replies a run ends a chat's process but keeps what its work holds:
  its lease folder, the turns it holds or waits for and its place on a merge train
  (`releaseChatProcess`, the relay's `release` job without `closed`), so a worktree it claimed in
  one reply is still its own in the next. Until 2026-12-03 each reply's end closed the chat, which
  let another chat take that worktree between two steps of one run. Once the run ends it closes
  the chats it started (`RunDriver.closeChats`, `release_conversation` with `closed`, deferred to
  the end of a reply still running), whose leases, turns and cars go then; an orchestrator's chat
  and a chat of yours a dynamic workflow wrote to keep theirs.
- **Its commands.** A Command step's command, a Watch trigger's look and a Screen action step's
  action run as jobs of the screens' runner (`src-tauri/core/src/screens/jobs.rs`), which wait at the
  gate before they start (`jobs::Gate`, `reservations::Ticket`) under an id of their own in a
  chat's place: `workflow:<run or workflow>:<job>`, or `screen:<screen>:<job>` for a screen's
  action. A light one runs at once; any other waits while a measurement holds the computer, and a
  build for its slot and a run for room as a chat's do. Once it runs it holds its grant
  (`AGENT_STUDIO_PC_CHAT` and `AGENT_STUDIO_PC_GRANT` in its environment) and counts as work in
  progress, which keeps a window closed until it ends or stays idle, and as work beside a
  measurement in the report: on Windows its processes run in a job object of its own, all of them
  its work (`Jobs::adopt_command`), and inside WSL those carrying its `AGENT_STUDIO_JOB`
  (`screen-run.sh`). While it waits its record says for what (`waiting`: `computer`, `build`,
  `room`), which a Command step's card, the run's line and its history show as Waiting for the
  computer, Waiting for a build slot or Waiting for room to run, and a Watch trigger's settings in
  place of Looking…; a stop ends it before it ran. A Screen action step reads as running while its
  action waits. A screen page's own jobs (`studio.run`, `exec`, `start`) never wait: the page is
  the user's.
- **Its names.** `pc_status` calls a job a workflow's command or a workflow's screen action with
  its id, and the Reservations window, the sidebar and the reply cards name it by its run,
  workflow or screen (`pcJob` in `src/lib/pc-reservations.ts`). `chat_message` refuses to
  write to a job, and `pc_stop` to stop one that runs.
- **Its orchestrator** reads that agents on one computer share it (build slots, landing turns,
  measurements), so more agents building on one computer wait in line rather than finish sooner.

## Whose a process is

On Windows each chat CLI runs in a job object of its own (`jobs.rs`), which every process it starts
joins, an editor left open included, so a process is the chat's however it was started. Jobs limit
nothing, never end their processes, and are dropped once none of their processes runs.

Until 2026-12-16 that job let its processes leave when they asked to. Git Bash's programs (MSYS's,
and Cygwin's) ask by themselves whenever the job they are in lets them, so whatever a chat ran there
was outside its job. Its commands read as idle, which a measurement's window does not wait for and
which costs the chat holding a landing turn that turn after twenty minutes. And a shell of theirs
that becomes another program ends as that program begins, so what a script there ran, such as
`npx playwright test`, `npm run` or a command under `timeout`, had no parent left to tell whose it
was and read as the user's own: a chat's browser suite, 41 processes of Edge and 8 of Node at 30% of
the CPU, or its `cargo build`, which then also took a second build slot as a build of the user's. A
job that lets none leave is no answer, since Windows then refuses a program that insists on leaving,
which starts nothing.

So a chat's job holds another inside it (`windows::Nest`), with the CLI in both. The inner one lets
its processes leave, and what leaves it is still in the chat's. The app hears of each process as it
begins, from the port that also tells it which to hold (above), and puts one that left back in the
inner job, so that what it starts may leave in turn. It has to be quick, since the process may ask at
any moment: it takes 0.2 ms at most for 99 of 100 processes, also with every core busy, and it lets a
process be once that is 30 ms old, which may have made jobs of its own by then. From the same
messages, which tell of ends as well, it remembers who started whom (`lineage.rs`), those that ended
included for as long as something below them runs. A process that ended let go of what it started,
but for a copy of a shell of Git Bash's: the shell that made it stands for it while it runs
(`Ancestor::standing`). One that another program started, as a CLI starts the shell of a command,
lasts as long as what it becomes, so once it ended the command did.

A program that leaves on purpose is the chat's no more, as if no job had held it: one that begins
outside the inner job though its parent, not one of Git Bash's, was inside. Unreal's trace server
does so, which every editor on the computer shares and a hand-over must not close.

A process outside every job, or that left its chat's, is Agent Studio's when the app
started it; a session's outside Agent Studio when it runs under Claude Code or Codex
(`machine::SESSIONS`): the Claude app's, which runs its windows and its Code sessions as processes
of one name, Claude Code's in a terminal or an editor, or Codex's; the system's when it runs
outside the signed-in session (Windows' services); and the user's otherwise, which is also how what
those sessions run through scripts of Git Bash reads, since no job of Agent Studio's holds them.
WSL's processes run inside its virtual machine, which Windows shows as one
process (`vmmemWSL`): it is WSL's, and when the chat measuring runs in WSL it counts as that
chat's own processes, since other chats' commands wait meanwhile. A WSL chat's own process on
Windows is the `wsl.exe` that runs its CLI, whose job keeps its launch followed while it runs.
Linux server hosts tell processes apart by their parent chain.

The CPU, memory and GPU meters at the foot of the sidebar tell Agent Studio's part of the computer
by the same owners ([RESOURCES.md](RESOURCES.md)).

## The report

`pc_release` returns, and `reservations/history.jsonl` in app data keeps one JSON line per
reservation:

- when the window opened after the reservation, and how long it stayed open;
- what kept it closed, each chat's command with how long it ran meanwhile. What came and went beside
  older work kept nothing closed: the history counts it (`meanwhile`: its commands and chats, and how
  long they alone kept the window closed), and lists of it only what ran while no older work did, for
  that time (`Reservation::kept_closed`);
- the chats asked to hand over, or told that the window waited for their background work alone, with
  when they read that, how and when it ended, and what their CLI stopped;
- what was stopped for it, and by which chat: a chat's stops go to the reservation it holds,
  or to the one it makes next in the same reply, since a chat clears the computer before it
  reserves as often as after;
- other chats' work that ran while it was open anyway (work left running, commands of a chat
  whose gate could not run, idle work a reading then found busy), the idle work it opened beside
  that stayed idle (`idle`), and the processes that waited for it to end, by chat and program;
- the computer while it was open, read every two seconds: CPU on average and at most, the
  measuring chat's processes apart from everything else, memory in use and free, and the busiest
  and largest other programs with whose they are;
- whether the measurement ran beside other heavy work, whoever ran it (requested 2026-11-24):
  the Measurement line reads `clean`, or `ran beside other heavy work` with each thing that did:
  another chat's command or MCP tool call that ran while the window was open, unless it stayed
  idle, and every owner
  whose processes used at least a whole core and 5% of the computer in two readings or more
  (`machine::Window::beside`): a chat's programs, the Claude app, Claude Code or Codex outside
  Agent Studio, Agent Studio, the system, WSL or the user's own. The history keeps it as
  `contaminated` and `ranBeside`. A window that never opened measured nothing;
- how long other chats waited in `pc_wait` because of it, split by what kept the window closed
  at the time (time several things shared is split between them), and how many commands and MCP
  tool calls waited.

A reply waiting in `pc_wait` counts that time as **Waiting for the computer** in its time ledger
(`held`, in the On hold family of the Time report), or as **Waiting for a build slot** (`slot`) or
**Waiting for its turn** (`turn`), as the broker tells the ledger what it waits for
(`Ledger::held_for`). A chat that waits for its turn alone waits for that even while a measurement
holds the computer, and the measurement's report leaves its wait out (until 2026-11-26 the hold came
first, and 43 of one chat's 172 minutes in line for a landing turn read as held). The release's record in Work history carries the verdict as facts
(Measurement, and Ran beside with each thing on a line), which the Time report lists below the
time on hold, response by response, with how many of them ran beside other work.

## In the window

A gauge in the sidebar's footer, beside Connections, is always there on the desktop (requested
2026-11-26; until then it showed only while something waited) and opens the Reservations window. While
the computer is reserved, or chats' builds wait for a slot or chats for a turn, it names the chat and
its purpose on hover with where it stands (waiting for a lull, for commands or for chats to hand
over, measuring, chats waiting, reservations in line, builds and turns waiting), in the warning
colour while other chats' work finishes and in the accent while the measurement runs; otherwise it
is quiet and says Reservations. Builds, runs and branches landing that keep nobody waiting leave it
quiet too, and its hover counts them. The window follows reservations through `studio-pc` events and
`pc_state`; nothing about them is saved or synced.

Each chat's row in the sidebar marks where it stands with this computer, before its plan's count
(requested 2026-12-07) and running time, as the monitoring pulse marks a monitor (`pcMarks`,
requested 2026-11-26): the gauge while it reserves the computer, its needle idling low, then in the
accent once it measures, the needle swinging up to read, as the footer's does then
(`GaugeMark.svelte`, requested 2026-12-06); an
hourglass in the warning colour, its sand running and the glass turning over
(`HourglassMark.svelte`), while it waits for the computer another chat reserved, a place in line to reserve it, a build slot, room for
a game or test run, its turn, or its branch's merge train (`waiting` in
`pc_state` names the chats waiting in `pc_wait` for the computer, `trains` the trains and their
cars); in the accent what it has under way once such a wait ended (`WorkMark.svelte`, requested
2026-12-16: "add both the icon and the info card while running the thing (not just while waiting)"),
a hammer that strikes while it builds, a flask that bubbles while it runs tests, a gamepad that
rocks while it runs a game or an editor, and a train that rolls while its branch lands on a merge
train; a quiet flag while it holds a landing turn.

A row shows one icon at a time (`rowIcon` in `src/lib/row-icon.ts`, requested 2026-12-16: "I'm not
sure I like multiple icons, why it shows a hourglass together with other icons?", after a chat that
built while its branch waited for a train showed both, and one that tested under the landing turn a
flask and a flag). What runs wins, its measurement included, and of several the one that began first,
so the icon stays until that ends; the hourglass, or the gauge of a reservation whose window has not
opened, shows only while nothing of the chat's runs, and the flag only beside neither. The marks of
the chat's other states take part: a question that waits for your answer stands alone, in the running
time's place, then come a compaction, a snooze, a usage limit ([USAGE.md](USAGE.md)), and, after what
runs, a Monitor's pulse. Only the envelope of a message another chat sent joins them, until it is
read. The row of a comparison shows the first of every run's. Its hover and accessible name say
everything that holds, what runs first, as the cards of the chat's running reply do. With
Sidebar animations off in Settings → Appearance (requested 2026-12-07) these marks stand still, and a
message between chats shows its envelope without its wire.

The running reply of a chat that waits shows a card in the warning colour (requested 2026-11-28:
"render a full card in warning, with the reason and what is waiting"; `pcHold`,
`PcHoldCard.svelte`, `MessageView`'s `onHold`) where its wait shows: in place of the live row of its
running `pc_wait` call, else at the end of its live work, and never above the work, which a reader
following the chat would not see (a card under the reply's heading did until then). It says what
the chat waits for and since when; whose reservation, turn or train that is and what for, the chat
named opening on a click; where that measurement stands (measuring for how long, of about how many
minutes, or what work in progress its window still waits for, with whose it is and since when);
for a build or a run, why it waits (too little free memory, a processor the builds running keep busy, the
last build still growing, builds ahead of it) beside the builds running or the work holding memory; and the facts:
what the chat waits to run (the command or MCP tool call the reservation refused it last, with its
description), its place in line, the other chats waiting. The chat whose own reservation waits for
its window gets one too while it calls `pc_wait`, saying for whose work, and Reservations opens the
window. Its heading's live label says what it waits for in place of Responding. `pc_state` carries
what this needs: `waits` (each chat waiting for the computer, since when and what it asked to run,
`Reservation::wanted`), each window blocker's `since`, each slot's `why` and `need`, each grant's
`label`, and, while builds or runs wait for room, `builds` (the builds running, chats' and others',
and the memory free for new work, `note_builds`).

What a chat has under way is in `works` of `pc_state` (`WorkView`, `works` in
`reservations.rs`), earliest first: each call of a running reply that builds or runs an engine, a
workflow's job and a merge train's build, with its label, since when, the memory its grant sets
aside and how long it waited for its slot or for room, and for a run whether it is tests, a game or
an editor (`builds::run_kind`). It is told by the calls and not by the grants, which may outlive a
build that compiled nothing by up to half a minute. A build a reply left in
the background stays its chat's until the CLI no longer lists it; a game, an editor or tests do while
the chat still replies (a message that took the reply over), and left running after that they mark no
row, as a server does not. The window is told as work begins and ends, whether or not anything is
reserved, and shows a build or a run once it has gone on for two seconds, so that one that ends at
once never flickers, or at once when it waited, in the place of its wait (`pcTaskShown`).

The running reply of a chat with something under way shows it in a quiet card at the end of its live
work, above a wait's (`pcActive`, `PcActiveCard.svelte`, `MessageView`'s `underWay`), a part for
each: its builds, its tests, its game or editor, with each command, the memory set aside, how many builds
run side by side, how long it waited and the chats waiting for room; its measurement, with what it runs
and who waits for the computer; its branch on a merge train, with the repository and who rides with
it or waits for the next; and each turn it holds, with who waits for it and whether it may have
stalled. The chats it names open from it, and its gauge opens the Reservations window. While its
agent waits with `pc_wait` for its branch to land, the card takes that call's row and the heading
says Landing on the merge train. On a single line a command leaves out the folder it first goes to
(`pcShortLabel`), which its hover keeps. A comparison's columns show both cards in each run's reply.

The Reservations window and the Time report close on a click on their backdrop as they do on Escape
and their close button, through the page's own close: until 2026-11-26 the backdrop closed the
`<dialog>` alone, the page went on holding it open, and the next click opened nothing.

The gauge opens the Reservations window (`ReservationsDialog.svelte`), which `/reservations` also
opens at any time. It shows what is waited for now, one card each, so that who waits, for what and
on whom reads at a glance (requested 2026-11-28: "I can't know what they're waiting or who they're
waiting"): The computer (the chat that reserved it and where its measurement stands, its scope when
it holds GPU work alone, what it means for other chats, the work in progress its window waits for,
the chats waiting for it with what each asked to run, and the reservations next in line); Builds and
runs (the memory free for more, the builds and runs under way with their memory
and the icon their chats' rows have for them, then those waiting with why); each named reservation (its holder, how long it has held it and
whether its reply ended or its work may have stalled, and the chats waiting for it); and each merge
train (the branches on it and those waiting for the next). Each row names its chat, what it runs or
waits to run, and for how long, and opens the chat; rows that wait are in the warning colour. Then
every reservation this computer's history kept (`pc_history`,
read whole, newest first): together, how many measurements, how many ran beside other work, how
long they waited to start and how long other chats waited; and each one with how long it waited
and measured, whether it ran beside other work and what that was, what kept its window closed,
the chats it asked to hand over, what was stopped for it, the processes held until it ended, the
computer while it was open (CPU, this chat apart, with WSL when it measured there, memory and the
busiest other programs with whose they were) and why other chats waited; then the turns the
history kept. A reservation that ends joins it
while the window is open. Its chat opens from it. Each computer's desktop app keeps its own
history, so the Viewer shows none.

## Chats begun before reservations

A chat agent learns of reservations from its first message (`tools::GUIDANCE`), and after a
compaction. A Claude session begun before Agent Studio 1.4.0 never read it, though each process
of its chat has the tools, and a system prompt cannot reach it, since Claude Code keeps the one a
session started with. Its next reply's context carries the guidance once (`guidance_added`,
requested 2026-11-25), as a session begun under an earlier rule for pages hears the current one:
the binding records `reservations_rule` once a session has it, and one written before
2026-11-25 has not, so a session begun on 1.4.0 hears it a second time.

## Not yet

- Holding processes that begin inside a WSL distribution while a window is open: a WSL chat's
  program that starts work then is in the report, under WSL's virtual machine.
- A Codex thread begun before Agent Studio 1.4.0 keeps the tools it started with: its commands
  and MCP calls wait like any other chat's, but it has no `pc_wait` to wait with, nor
  `pc_reserve` to measure with.
- Watching a WSL chat's work under a turn: its work runs where this computer's readings do not see,
  so a stalled build of a WSL chat holding a turn keeps it until it is released, its chat is closed
  or five minutes after its reply ends.
- A message reaches a chat with its next tool call, so a chat whose call hung hears that its work
  may have stalled, or that its turn went on, only once that call ends; the Reservations window and
  the sidebar show it at once.
