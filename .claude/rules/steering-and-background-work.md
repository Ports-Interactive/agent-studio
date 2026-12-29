---
paths:
  - "src-tauri/core/src/providers/{steering,background}.rs"
  - "src-tauri/core/src/background_work.rs"
  - "src-tauri/core/src/background_work/**"
  - "src-tauri/core/src/protocol/workflow.rs"
  - "src/lib/{steering,background-work,monitored-chats,chat-finishes,finished-chats}.ts"
  - "src/lib/monitor-watch.svelte.ts"
  - "src/lib/components/{BackgroundWork,NativeWorkflowPanel,MonitorMark}.svelte"
  - "native/src/composer/steer.rs"
  - "native/src/model/background.rs"
  - "native/src/panel/native.rs"
---

# Steering and background work

**A steer** goes into the running turn, on its own run and account. It never stops or restarts a reply.

- Only what the CLI confirmed is recorded. What failed stays in the draft, and nothing unconfirmed may go on running once the turn is over.
- It shows as its user's own message where the reply took it, between the two parts it divides. The reply stays one saved message.
- Never add a field to a receipt, which earlier releases validate strictly: its place stands beside it (`steeringPlaces`).
- Codex takes images, skills and mentions along; the others take plain text, and the rest waits for a later turn.

**When a reply ends.**

- One with tools ends only at a result after the CLI replayed its message: a resumed session first reports what its earlier CLI left behind in a turn of its own.
- Background agents, workflows and what the agent said it waits for (`await_background_tasks`) hold it until the model has read their reports, not only while they run. Servers, Monitors and undeclared commands never do. Never end one on the count of running tasks alone: the CLI says when its session rests.
- A report that begins another turn begins the answer anew, so what was said before stands among the work.
- While it only waits, the next message takes it over with its process, and the new reply lists what still runs. A refused take-over leaves the message in the queue.
- Stop ends only what the reply had declared or delegated, and interrupts each turn the CLI still begins until none is left. Cancelling its queue would lose a report.

**A chat with a Monitor at work has not finished** (the owner's words): no alert, chime, push, dot or count until that is over, on every device.

- It stays so through each turn a Monitor's event begins, and up to fifteen seconds after a Monitor's end, in which the agent may arm the next one.
- Only a completed reply waits: a failed or stopped one and a question are told at once. Servers keep no chat from finishing.
- Other devices know it from the running computer's heartbeat. One that was silent for five minutes keeps nobody waiting. Shut down when chats finish never waits for Monitors.

**Background work shows under the chat's latest reply,** what earlier ones left running too. Go by the CLI's own signals and its list of live tasks, never by a guess. Codex tells of what it left running only when asked, as a reply ends. In 2.0 one item can be stopped by itself: whoever holds the CLI's input asks, and a request nobody took is never sent later.

**Claude Code's own Dynamic Workflows** are not Agent Studio's workflows. They run through ordinary chat, and there is no button for them. Scripts, prompts and output stay off their cards. Only a person's own words are marked as such (`origin.kind=human`).
