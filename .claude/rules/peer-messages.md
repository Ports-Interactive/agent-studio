---
paths:
  - "src-tauri/core/src/reservations/peers.rs"
  - "src-tauri/core/src/peer_replies.rs"
  - "src/lib/peer-replies.ts"
  - "src/lib/components/MessageFlights.svelte"
  - "native/src/chat/story/people.rs"
  - "native/src/sidebar/{mail,flights}.rs"
  - "native/src/panel/work.rs"
  - "src-tauri/core/src/protocol/activity/letters.rs"
  - "src-tauri/core/src/wsl-sessions.sh"
---

# Messages between sessions, and turns a CLI begins by itself

**Messages between chats** come through `chat_message` or Claude Code's own SendMessage, and count alike: on the sidebar, in the reader's Work history, in the side panel.

- A list of a chat's messages reads all three ways they come: as a `receivedMessage` of a reply that works, and between replies as the message that had it answer, with `senders` or `fromChat`. What Agent Studio tells an agent comes the first way too and is no chat's.
- One sent and one received have a mark each: an arrow away, and an envelope.
- Several of one session may be read under the first one's id. One that is refused or repeated is dropped; one sent between permission modes is held and ends after five minutes, unless both come into one mode before, as when a plan is approved. Only the sender's CLI says so. An envelope never outlives whoever could read it.
- Only the answer tells a message to another session from one to a sub-agent of the chat (`msg_id`). The words of the second kind stay out of every record. Never wait in the reply's loop to find out whose session it was: that loop has Stop and the hooks to answer.
- A record never says that a message was held, refused or dropped: the sender's CLI tells that of a session alone, often once the reply is over, and a held one may still get through. It was tried and taken out.

**A turn a resting CLI begins by itself** becomes a reply of the chat: after another session's message, or as background work reports (the owner: "Show them as replies").

- It is taken over only while nothing runs for the chat but a reply that is over and is being saved, with the last reply's settings, and never for an orchestrator.
- A quiet line above it says what began it. It brings an archived chat back, and ends a rewind that could be undone and a plan to go on after a limit.
- The app adds the message and the reply itself, with ids a window uses too, so the chat has them once.
- **It runs at once, and joins the chat only once the replies before it are saved.** Claude Code begins it milliseconds after the turn before. A turn that waits to run has hooks nobody answers; one that joins early leaves two replies running, and the first is read as interrupted.
- The session's record names it as it begins, so a copy that lost its fields through an older relay still resumes, and a rewind can cut there.

Run `node scripts/native-messages-smoke.mjs`, two real agents that write to each other, after a change to any of this.
