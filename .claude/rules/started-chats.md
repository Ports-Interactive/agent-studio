---
paths:
  - "src/lib/{started-chats,started-by,chat-tools,chat-calls,related,subchats,schema-export}.ts"
  - "src/lib/components/StartedChats.svelte"
  - "src-tauri/core/src/providers/{chat_calls,workflow_calls}.rs"
  - "src-tauri/core/src/started_chats.rs"
  - "native/src/model/started.rs"
  - "native/src/sidebar/subchats.rs"
  - "native/src/chat/story/{started,cards}.rs"
  - "native/src/panel/crew.rs"
  - "native/src/panel/crew/**"
---

# Chats that agents start

An agent starts another chat with `chat_start`: an ordinary chat, the user's to open, write in, stop and delete, that names the chat whose agent started it (`startedBy`, which never changes and is kept through every merge).

**Whose news it is** is decided in `started-chats.ts`, which the app and the relay both read.

- While it answers its starter it is quiet: no alert, dot, push, badge, chime or idle compaction (the owner's words). A question it asks the user rings, and counts once for the chat above it however many ask. Its reply to a message they wrote there rings and does not count.
- Whose words a message is, is told by its sender alone, never by a missing `result`: earlier versions saved every message with one.
- The core fills in what the schema calls a `default`. Export a schema the core reads with `leaveOut`, or an optional field comes back with a value nobody wrote.

**Where it shows.**

- Under its starter's row while it works, and once it ended only where `sidebar.md` says so, nor a count of those (the owner's words). Sub-chats in the toolbar, and Work in 2.0, list all of them for as long as they exist. What that lists stands twice, in `related.ts` and in `panel/crew.rs`: change both, and give `related.test.ts` and `panel/crew/tests.rs` the same cases.
- In 2.0 a line under its head says whose it is, as under that of a sub-agent, and its print has a speech bubble wherever it is listed (the owner's pick).
- A reply has cards of the chats it started only while it runs, or in 2.0 where a limit or a failure stopped it, never once it ended well (the owner's words).

**Its answer comes back by itself.**

- A starter whose reply ended has not finished while a chat works for it or ended unheard. It goes on with a message of the results as soon as it may. That message never joins the queue, which is the user's.
- What it has yet to hear is kept from the moment the chat is seen at work, never from its end: one on another computer ends only by sync, and the starter would count as finished for a moment, with an alert.
- Never wake an agent over a chat the user stopped, or for one they put away or stopped, or over a workflow's own chats.
- The app does all of this itself (`started_chats.rs`). The window's copy stays for an app that says it does not: change both together. What a starter has yet to hear is in memory alone and ends with the app.

**The tools.**

- The call's id is the started chat's id, so a call taken up again starts nothing twice. An agent reads, messages and stops only the chats it started.
- Refuse plainly what could not answer (Plan mode, an account signed out, offline or at its limit), saying what there is. Never ask the user, and set no limit on how many or how deep.
- The guidance says when a chat is worth starting, and never asks an agent to start one: the owner prefers one agent.
- A Codex model in code mode looks for every tool among those its scripts reach, so the description says where `chat_wait` is.

No mock shows what models make of the texts, or what the app fills in as it saves. After a change to a text run `node scripts/started-chats-native-smoke.mjs <a QA build of 1.x>`, where a real Claude and a real Codex work with the tools. After a change to what these chats save run `node scripts/native-started-chats-smoke.mjs`, where a Claude starts one and is woken by it in 2.0.
