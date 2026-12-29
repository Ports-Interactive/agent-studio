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

**How many builds run at once has no number:** it follows from what earlier builds took (the owner: "can't this be fully dynamic").

- A build always starts alone. Beside others it starts once what its kind usually takes is free beside what the work under way may still take. Averages add up, and what strays above them pools.
- A build teaches the threads it wanted, never those it got: these shrink as the processor fills and would let ever more start.
- What a script, a game or a test run is granted is its ceiling. All of it counts against what Windows can still promise from the start, and against free RAM only as it takes it, or one script lets no other build begin.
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

- A chat that waits shows a card of what it waits for, why and on whose work, at the end of its live work and never above it. What it has under way shows the same way, in the accent, and moves while it lasts.
- One that did not wait shows after two seconds, so that a check that ends at once never flickers. Work left running after its chat stopped replying marks nothing, but for a build.
