---
paths:
  - "src-tauri/core/src/reservations.rs"
  - "src-tauri/core/src/reservations/**"
  - "src/lib/pc-reservations.ts"
  - "src/lib/components/{ReservationsDialog,ReservationSettings,PcActiveCard,PcHoldCard,PcLabel,GaugeMark}.svelte"
  - "native/src/reservations/**"
  - "native/src/model/reservations.rs"
  - "native/src/settings/reservations.rs"
  - "docs/promises/reservations.md"
---

# Reserving the computer to measure

Chats run side by side, and only a measurement takes the computer for itself. docs/promises/reservations.md has the whole of what is promised, the decisions about reservations, waits, builds and landing the figures behind the rules. Builds, landing and turns are in `reservations-builds-and-landing.md`.

**What it promises.**

- First come, first served, and no limit on a reservation, a wait or a line. It ends with `pc_release` or with the reply that made it.
- Waiting costs a chat as little as it can, and a chat may work on as long as it keeps nobody waiting (the owner's words). What comes for it (its window, its turn, a slot, a message) reaches it whether or not it waits.
- Claude and Codex chats wait alike (the owner: "I want parity between the two").
- **A refusal, never a held answer,** for a measurement: it may last for hours, and Claude Code refuses a call whose hook does not answer. A build that waits only for a slot or for room is held at the gate for two minutes, 20 seconds in Codex, and refused then.
- What a reply leaves unanswered as it ends, a held hook or a call of these tools, is answered then: Claude Code waits for both for good.
- Work in progress always finishes. Programs that begin in other chats while a window is open are frozen at their birth and run again when it ends, also after a crash.
- `chat_message` reaches a chat that replies with its next tool call. Of its sub-agents only one in `pc_wait` reads it too, and leaves it for the chat's own agent. What nobody read goes back to its sender.

**When the window opens.**

- At the first moment no other chat runs heavy work. Idle work does not count: a chat's work under a quarter of a core for ten seconds. A reading that failed or is old tells nothing.
- For three minutes, unless Settings says otherwise, it waits for such a lull and holds nobody. Only then do the others start no more than what usually ends within five minutes, by how long its kind took before. Once the older work has ended nothing but light commands, and short work while something let in usually takes five minutes more.
- Once what keeps a window closed has run for half an hour, it holds nobody but games and editors: sixteen chats, and then twenty, lost thirteen hours to one merge train. What its agent hears says that this may take long.
- What was let in lets others start in its turn, each round of it only after twice as long as the one before (`lets_after`), or a chain of jobs keeps a window closed for good, those too whose kind usually ends soon.
- Older work counts only while it works, or windows would never open, and not at all once the window opened. A reading tells of a whole chat, so each command keeps a record (`Seen`): an idle chat tells that all of them rest, a busy one that the one begun last works and the others may (`says`). Never rank them by what they did before: a pause, a server or a poll made the wrong one the worker for hours.
- A window never opens beside what the gate has let start, which counts from the gate's answer on.
- A light command only reads. Whoever adds to `light.rs` puts a month's real commands through the rule: no build or run may turn light. `light::statements` and `builds` see through the same constructs: what one learns, the other learns.
- A call that has not begun is no work: a `pc_wait` and a build in one message once held every slot for two hours.

**Background work never keeps a window closed for good.**

- Handing over has the chat's own CLI stop it, then closes what is left, and holds that chat's commands. The answer names each with what became of it: never say that nothing runs without having looked.
- A window that waits for nothing that ends by itself tells the chats whose work that is after 20 seconds, and the one that measures a minute later. Tell nobody of work that ends by itself, however long it takes.
- `pc_release` with `background: true` stops that work and nothing else. A bare one never may: a chat that gives up its place would lose the editor it works with.
- What only ends by itself, as `gh pr checks --watch` does, is no reason to stop a Monitor: nothing else may bring its agent back.

**Who waits for what.**

- Each agent has its own place, slot and grant, a sub-agent too, and they go as it ends. A sub-agent never hears of or gives back its chat's turn.
- A wait ends with whichever comes first of what its agent waits for, and the rest keeps its place. The answer names what still waits. With nothing turned back it lasts only while nothing may start: agents call `pc_wait` out of habit.
- Ask `Reservation::holds` with the work's `Load` who a measurement holds, never the first in line alone: a place it holds must not stand before the measuring chat's own build.
- `scope: "gpu"` is for the GPU's own clock alone. Frame times need the whole computer, since the processor feeds the GPU.

**Whose a program is.** Each chat's CLI runs in a Windows job of its own that lets nothing leave and limits nothing but its priority, below the user's own programs (`Jobs::measures` and `Jobs::in_front` are the two exceptions), or a chat's browser tests read as the user's programs. Git Bash's programs leave a job that lets them: put them back as they begin, and tell who started whom from what was told then, never from the parents that still run.

**What agents read** says what waits at that moment, and never how to get a longer command through. After a change to these texts or to a rule, replay real reservations with what the held agents ran next, and count the measuring chat's waiting too. Then play some random days, which find in a minute what no single case shows: `AGENT_STUDIO_DAYS=2000 cargo test --lib whatever_chats_run`.
