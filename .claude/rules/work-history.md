---
paths:
  - "src/lib/{activity,activity-groups,tool-output,live-output,tool-presentation,file-changes,plans,reasoning,proposed-plans}.ts"
  - "src/lib/{shell-parser,command-reads,read-summary}.ts"
  - "src/lib/tool-output-images.svelte.ts"
  - "src/lib/components/{ToolActivity,ToolResult,ToolResultImage,ToolIcon,FileChanges,DiffTable,ReplyFooter,PlanPanel,RunningReplyTime,MessageView}.svelte"
  - "src-tauri/core/src/protocol/{activity,hooks,reasoning,file_changes,plan}.rs"
  - "src-tauri/core/src/protocol/activity/**"
  - "src-tauri/core/src/{command_reads,command_kind}.rs"
  - "src-tauri/core/src/command_reads/**"
  - "src-tauri/core/src/tool_output.rs"
  - "src-tauri/core/src/tool_output/**"
  - "src-tauri/core/src/live_output.rs"
  - "src-tauri/core/src/live_output/**"
  - "src-tauri/core/src/context/hooks.rs"
  - "native/src/work/**"
  - "native/src/chat/story/**"
  - "native/src/panel/{work,changes,diff,results,details,time}.rs"
---

# What a reply did: its work, results and footer

**Calls.**

- A call's record tells what ran, how long and how it ended, from what the CLI reported. Raw messages of other servers, output, input typed into a terminal and process ids never go into it. A target nobody reported is said to be missing, never made up.
- Every call of a reply is recorded, however many. Work for each event stays linear in their number: find a call through the index of the reply's blocks, never by a search (one took 66 seconds over 14,708 events).
- A call that ended never comes back to life, and time that ran side by side is not added up.
- Claude Code runs the calls of a message in order, those that only read side by side, and says nothing as a held one begins. The decoder tells it by the same rules (`activity/queue.rs`): such a call shows Waiting, and its own time leaves the wait out. Never show the file a waiting call names: it may be the one the command before it is replacing.
- Hooks show as metadata alone. Their commands, output and the text they put into a prompt stay out of the interface, the record and exports.

**Results stay on the computer that ran them,** whole, in `tool-output/<run>/<call>/`, for as long as a saved chat names the run.

- Never put them into the workspace, which is saved and synced whole. The synced record has their size alone.
- Other devices ask that computer for one, by run and call, never by a path. Show it as inert text.
- A result is whole though its CLI shortened it: the rest is copied from the CLI's own file as the call ends, and only from the CLI's own folders.
- **A running command shows what it prints** as its reader opens it (2.0). It costs the agent no token and the command no time: never put anything between a command and its CLI, and read nothing for a call nobody has open, but for a run of tests in sight, whose tests are counted as they end (`work/tested.rs`).
- **What a call let its agent see its reader sees too** (2.0): the pictures of a look at a file stand small beneath its line, each with its room from the first frame. An opened call stands alone or in the list of several, whose sheet has rules of its own: hold what it shows to its size in both.

**A command that only reads is a read,** and says what it read.

- It is told from the command's text alone, and never saved. Whatever the reader does not know, or what writes, makes it a command: teach it a program with each of its flags that writes, runs, waits or follows, and add a case both ways.
- It stands twice, for the page (`shell-parser.ts`, `command-reads.ts`, `read-summary.ts`) and for the core (`command_reads.rs`). Change both together, add to `command_reads/cases.json`, and compare them over a copy of real chats (`REAL_CHATS=<copy> npx vitest run src/lib/command-reads.test.ts`, then the ignored test in `command_reads/tests.rs`).

**How work shows.**

- In the page, calls that ended fold into quiet groups with an exact count for each kind while a reply runs, and each running call has its row. In 2.0 each call keeps its line, and what is done folds only once it is out of sight, so that nothing one reads moves by it. What a reader opened stays open in both.
- What failed is told by its words alone, without an icon (the owner's words): red in the page's groups, "failed" at the end of a step's line in 2.0. A sub-agent's failed calls count apart, so that one that went on never reads as failed.
- When it ends, its work stands closed under Work history: just that name, no counts, no filters. Comments and reasoning stand there in the order they came, never in the answer or in a later prompt.
- Paths show their last folder and name, whole on hover. A row whose agent said what a command is for begins with that.
- Reasoning is what the provider tells of its own: nothing encrypted, nothing of a sub-agent, and none where none was told.

**What ends a reply.** In the page a footer: its time, Files edited, Memories, Plan, workflows and background work, each closed at first, one open at a time, all as wide as the reply (the owner's words). In 2.0 one quiet line whose parts open the side panel, and below it the skills and memories (`memories.md`). What a running reply tells of itself stands at its end, never above its work.

- Files edited come from the edit tools' own results: never from a command's output, from prose or by reading a path. A diff nobody has is said to be missing, and a reply that recorded none is not one without changes. Memory files have a card of their own (`memories.md`).
- A cost or time nobody told stays unknown. Never work a charge out of a subscription's limits.
- The page has no button there that copies the answer. 2.0 has one.

**Plans.** A reply's plan is that of its own agent, never of a sub-agent's, and nothing is taken for done from the answer's text. Claude Code keeps its tasks for the whole session, so a reply that takes one up records the whole plan, and of two plans with a task in common the later one stands for both (`plan::replace`). Codex gets a tool of ours for it (`studio_update_plan`).
