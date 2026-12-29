---
paths:
  - "src-tauri/core/src/providers/codex_*.rs"
  - "src-tauri/core/src/providers/up_next.rs"
  - "src/lib/{persistent-mode,codex-goals}.ts"
  - "src/lib/components/{GoalBar,ChoiceSlider}.svelte"
---

# Codex chats

- A Codex chat is an app-server thread bound to its chat, account, environment and folder. Titles still use `exec`.
- Keep Codex's own feature defaults: four overrides of ours had gone dead without anybody noticing.
- **Tools used now and then are held back** (`HELD_BACK`): every request and every sub-agent carries the others. The guidance names them and has the agent read a description before its first call. A thread keeps the tools it began with.
- The profile's own level is the default one. Name it with each turn: a turn's `collaborationMode` overrides the thread's.
- A skill that was offered is not one that was used. A step whose end never came stays unconfirmed.
- **A provider's feature goes into the control its own app uses.** So Persistent is a reasoning level, never a button (the owner's words).

**Persistent mode:** the agent works on by itself for hours, and rests between its checks without using the model.

- It counts from the next message and is never remembered for new chats. A drag past the levels stops at the highest one: choosing it takes a rest there, a click or one more key. (2.0 still chooses it as a drag comes over it, a fault.)
- It is saved beside the level (`persistent`), `false` once off and never left out, so that a copy without it is known to come from an older app, and keeps the one a device knows (`samePersistence`). Never save it as the level: earlier releases would refuse the whole chat.
- What the agent says on the way is a comment that alerts as an end does. Its questions hold nothing up. What the user sends goes at once and wakes it.
- **Only a message to the turn ends a rest before its time.** So an answer, another chat's message, the end of a call and a chat that waits for what this one holds each send one.
- A rest never ticks, so a reply at rest saves and syncs nothing. The computer stays awake for it, and an update and Shut down when chats finish wait for its end.

**Goals:** a thread with an active goal begins its next turn by itself. The reply follows those turns as its own until the goal is no longer active, and Stop pauses it. The latest state stands above the composer, as in Codex's app.
