---
paths:
  - "src/lib/{started-chats,started-by,chat-tools,chat-calls,related,subchats,schema-export}.ts"
  - "src/lib/components/StartedChats.svelte"
  - "src-tauri/core/src/providers/{chat_calls,workflow_calls}.rs"
  - "src-tauri/core/src/started_chats.rs"
  - "src-tauri/core/src/started_chats/**"
  - "src-tauri/core/src/reservations/asked.rs"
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
- What it has yet to hear is kept from the moment the chat is seen at work, or as one that ended since the last look, never from its end alone: one on another computer ends only by sync, and the starter would count as finished for a moment, with an alert.
- Never wake an agent over a chat the user stopped, or for one they put away or stopped, or over a workflow's own chats.
- The app does all of this itself (`started_chats.rs`). The window's copy stays for an app that says it does not: change both together. What a starter has yet to hear is in memory alone and ends with the app.

**To chats it did not start an agent writes too,** in 2.0 and by the app alone (`started_chats/`). docs/decisions/a-chat-at-rest-goes-on-where-needed.md says why it is so.

- Never keep a message for later in a chat at rest, and never start one for which nothing is needed. The agent says in `answer_goes` where the answer goes, and reads why a note went nowhere.
- Whose news a reply is, is asked of that reply and never of its chat, which an agent may ask something the moment its reply to the user ended (`toldReply`, `worksFor` with its run, `told_reply`).
- For whom something is needed follows from the messages alone (`requests.rs`): `answerTo` names who hears the answer, `neededFor` the message of that chat it is for, `goesOnWith` the message a chat goes on with, which so asks it for nothing whoever wrote it, `askedFor` marks what was written back, and `askedThrough` names every chat it came through, by which no workflow sets itself off. A copy that lost them gets them back (`sameMarks`), and a fork has none.
- A running reply says itself what its chat may lack here: what it answers (`coming.rs`), and in `awaits` which chats it waits for, which other computers read.
- What an agent needs comes back once, for the work it needed it for, or it hears why not (`follow.rs`). A question to a chat at work has a number, and nothing else passes for its answer. A chat has not finished while something it had others do for its answer is open.
- `StartedChats::one` is held from the look at something until it is taken or noted, across a send too, since several look at once. What cannot be told just now waits for the next look: a chat whose file is being replaced is neither deleted nor in use, and what this computer never had may have yet to come from another.
- What is news, and what an agent was told, goes by the runs of the replies (`looked`, `told`), never by a clock, by where one stands or by which came last: copies of a chat merge, and a reply that is tried again is gone.
- Before a chat goes on without its user, whichever way that comes, its account's CLI is asked what it has left, and that is looked at after it (`room.rs`).
- What waits in a chat for its user stays theirs: whatever new waits there goes into `left_to_its_user`.
- Say what an agent may do there, not only what it may not: one that was asked for a door code kept it from its own user's other chat.

**The tools.**

- The call's id is the started chat's id, so a call taken up again starts nothing twice. An agent stops only the chats it started, and the page's copy of the tools reads and messages no other.
- Refuse plainly what could not answer (Plan mode, an account signed out, offline or at its limit), saying what there is. Never ask the user, and set no limit on how many or how deep.
- The guidance says when a chat is worth starting, and never asks an agent to start one: the owner prefers one agent.
- A Codex model in code mode looks for every tool among those its scripts reach, so the description says where `chat_wait` is.

No mock shows what models make of the texts, or what the app fills in as it saves. After a change to a text run `node scripts/started-chats-native-smoke.mjs <a QA build of 1.x>`, where a real Claude and a real Codex work with the tools. After a change to what these chats save run `node scripts/native-started-chats-smoke.mjs`, where a Claude starts one and is woken by it in 2.0. After one to how agents write to other chats run `node scripts/native-any-chat-smoke.mjs`, and again with `--codex`: small models read a text another way than large ones do.
