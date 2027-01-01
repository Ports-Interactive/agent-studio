---
paths:
  - "src-tauri/core/src/reservations.rs"
  - "src-tauri/core/src/reservations/**"
  - "src-tauri/core/src/leases.rs"
  - "src/lib/pc-reservations.ts"
  - "src/lib/components/{HourglassMark,WorkMark,PcActiveCard,PcHoldCard}.svelte"
  - "native/src/reservations/**"
  - "docs/promises/reservations.md"
---

# Builds, turns and landing

**One ceiling for all heavy work** (`ceiling.rs`, docs/decisions/one-ceiling-for-heavy-work.md): so many builds, tests and checks of all chats at once, and memory that stays free for the user.

- A command whose words say it is heavy takes its place at the gate, where its own time limit does not run, and what it runs one after another stays in it. Programs count besides, as they begin: most heavy work begins in scripts agents just wrote. A new tool goes into `TOOLS` (`ceiling/names.rs`), with the subcommands that load the computer.
- All that waits stands in one line, in one order (`ceiling::turn`). A second one, however alike, once let a free place stay empty for good.
- Nothing heavy starts while less memory is free than stays for the user, not even alone: the owner's words. What a chat measures is bound by both limits too, and goes first.
- What a heavy program starts is part of it. Never hold one of those: a browser waits only so long for its own processes. Nor what a CLI starts for itself, as the servers of its tools.
- A script is known by what its last run did, and its first is never held.
- What hears of births waits for nobody, not even for the state's lock: it holds what may have to wait and hands it on (`Broker::follows_programs`). Whatever stays held is in `frozen.json` before anything else, or a crash leaves it standing for good.
- A label that other chats read names a program and nothing it was given: a password may stand there.
- A place at rest goes to the next. So two programs that wait for each other's lock go on by themselves. What a chat did before a command began says nothing of that command. What gets no processor on a full computer is not at rest, since chats run below the user's own programs: its threads are ready (`machine::Wants`).
- A place belongs to one command and one call. Whatever is kept for either is checked again as it is used, and counts as taken until then.
- Which command a program is part of, the line its shell was started with says (`names::given`). By its name alone, a script's tests took the place of the command beside it. What Claude Code gives PowerShell says nothing, so only there it goes by names.
- After a change to who waits or what counts, play a few thousand random days (`AGENT_STUDIO_DAYS=5000 cargo test --lib reservations::ceiling::days`, one alone as `2345-2345`): they check what is promised after every step.
- Whose chat it is takes a moment to find out: until then nothing of a workflow's may go before it.
- Where no job tells of births (WSL, a Mac, Linux) the command is all there is, a project's own script by its name included.

**Which builds fit beneath it has no number:** it follows from what earlier builds took (the owner: "can't this be fully dynamic").

- A build always starts alone. Beside others it starts once what its kind usually takes is free beside what the work under way may still take. Averages add up, and what strays above them pools.
- A build teaches the threads it wanted, never those it got: these shrink as the processor fills and would let ever more start.
- What a script, a game or a test run is granted is its ceiling. All of it counts against what Windows can still promise from the start, and against free RAM only as it takes it, or one script lets no other build begin. Windows promises several times the memory there is: what stays free for the user is measured in RAM.
- What work needs and what the window says it waits for are two things. Once one stood for the other, and a run started on less than it needs.
- A build counts from the moment the gate lets it start. One that waits for memory never reads that as much is free as it may need.
- A project's own build script sizes its compilers by the grant (`AGENT_STUDIO_PC_GRANT`), and Unreal's tools by the memory free as they start, so these have no kind.
- Judge a change of the rule on recorded builds before writing it, as docs/decisions/builds-start-by-what-they-took.md tells: several that seemed right cost more than they saved.
- A grant belongs to the call that asked the gate. The computer's memory is granted to an agent, and what its chat used before does not count as its own.
- "Run it now" starts one that waits at its user's word, but not while another chat measures.

**Turns.**

- One chat at a time lands on a repository, across all its checkouts. The full checks run before the turn. Under it only the last fetch, a merge, the checks that affects, and the push.
- A turn waits five minutes after its reply for the chat's next one, and ends at once as the chat is closed. A holder whose work stands still for ten minutes hears of it, and after twenty the turn goes on to the next.
- Git's landing steps count as light for the holder, also during a measurement: a commit and a push of seconds once waited 16 minutes, while main moved on.
- `pc_land` queues a branch on the repository's merge train, where its main checkout has `.agent-studio/train.json`. It lands the branch of the checkout the chat works in now, as Claude's CLI tells it with each hook; Codex tells none, so it names a `path`.

**Workflows and screens wait at the same gate,** under their run's or screen's name. The jobs of a screen's own page never wait.

**How it shows.**

- A chat that waits shows a card of what it waits for, why and on whose work, at the end of its live work and never above it. What it has under way shows the same way, in the color of work, and moves while it lasts.
- One that did not wait shows after two seconds, so that a check that ends at once never flickers. Work left running after its chat stopped replying marks nothing, but for a build.
